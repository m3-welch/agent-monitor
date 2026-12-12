//! Minimal herdr socket client: newline-delimited JSON over a Unix socket.
//! See herdr's `socket-api.mdx`. Unix only for now (Windows is out of scope).

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    thread::JoinHandle,
    time::Duration,
};

const TIMEOUT: Duration = Duration::from_secs(5);

/// One record from `agent.list` (herdr `AgentInfo`). Everything we don't
/// strictly need is optional so newer/older herdr versions still parse.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct HerdrAgent {
    pub pane_id: String,
    #[serde(default)]
    pub workspace_id: String,
    #[serde(default)]
    pub tab_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Agent kind, e.g. `claude`, `copilot`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_agent: Option<String>,
    #[serde(default = "unknown")]
    pub agent_status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_session: Option<AgentSession>,
    #[serde(default)]
    pub focused: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreground_cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_title_stripped: Option<String>,
    #[serde(default)]
    pub state_change_seq: u64,
}

fn unknown() -> String {
    "unknown".into()
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct AgentSession {
    pub source: String,
    pub agent: String,
    /// `id` or `path`.
    pub kind: String,
    pub value: String,
}

impl HerdrAgent {
    pub fn best_cwd(&self) -> Option<&str> {
        self.foreground_cwd.as_deref().or(self.cwd.as_deref())
    }
}

/// `HERDR_SOCKET_PATH`, else the default session socket if it exists.
pub fn socket_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("HERDR_SOCKET_PATH").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    let p = config.join("herdr").join("herdr.sock");
    p.exists().then_some(p)
}

#[derive(Debug, Clone)]
pub struct Client {
    path: PathBuf,
}

impl Client {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// One request on its own connection; returns `result`.
    pub fn request(&self, method: &str, params: Value) -> Result<Value> {
        let stream = UnixStream::connect(&self.path)
            .with_context(|| format!("connect {}", self.path.display()))?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        let id = format!("agent-monitor:{method}");
        let mut w = &stream;
        writeln!(
            w,
            "{}",
            json!({"id": id, "method": method, "params": params})
        )?;
        let mut reader = BufReader::new(&stream);
        let mut line = String::new();
        loop {
            line.clear();
            if reader.read_line(&mut line)? == 0 {
                bail!("herdr closed the connection");
            }
            let v: Value = serde_json::from_str(&line).context("herdr sent invalid JSON")?;
            if v["id"] != id.as_str() {
                continue;
            }
            if let Some(err) = v.get("error") {
                bail!(
                    "herdr {method}: {} ({})",
                    err["message"].as_str().unwrap_or("error"),
                    err["code"].as_str().unwrap_or("?")
                );
            }
            return v
                .get("result")
                .cloned()
                .ok_or_else(|| anyhow!("herdr {method}: response has no result"));
        }
    }

    pub fn agent_list(&self) -> Result<Vec<HerdrAgent>> {
        let r = self.request("agent.list", json!({}))?;
        serde_json::from_value(r["agents"].clone()).context("parse agent.list")
    }
}

/// Subscription filters: global lifecycle events plus status changes for the
/// given panes (herdr requires a pane id for those, and rejects the whole
/// request if any pane no longer exists).
pub fn subscriptions(pane_ids: &[String]) -> Value {
    let mut subs: Vec<Value> = [
        "pane.agent_detected",
        "pane.created",
        "pane.closed",
        "pane.exited",
    ]
    .iter()
    .map(|t| json!({"type": t}))
    .collect();
    subs.extend(
        pane_ids
            .iter()
            .map(|p| json!({"type": "pane.agent_status_changed", "pane_id": p})),
    );
    json!({ "subscriptions": subs })
}

/// A background subscription. Every pushed event sends `()` on `tx` (events
/// only mean "re-read now"). The thread exits on error, EOF or
/// `events_lost` — after sending one final `()` — or when stopped.
pub struct Subscriber {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    pub pane_ids: Vec<String>,
}

impl Subscriber {
    pub fn spawn(client: &Client, pane_ids: Vec<String>, tx: Sender<()>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let path = client.path.clone();
        let params = subscriptions(&pane_ids);
        let stop2 = stop.clone();
        let handle = std::thread::spawn(move || {
            let _ = run_subscription(&path, params, &stop2, &tx);
            let _ = tx.send(());
        });
        Self {
            stop,
            handle: Some(handle),
            pane_ids,
        }
    }

    pub fn is_alive(&self) -> bool {
        self.handle.as_ref().is_some_and(|h| !h.is_finished())
    }
}

impl Drop for Subscriber {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn run_subscription(path: &Path, params: Value, stop: &AtomicBool, tx: &Sender<()>) -> Result<()> {
    let stream = UnixStream::connect(path)?;
    // Short timeout so the stop flag is checked regularly.
    stream.set_read_timeout(Some(Duration::from_millis(250)))?;
    let mut w = &stream;
    writeln!(
        w,
        "{}",
        json!({"id": "agent-monitor:sub", "method": "events.subscribe", "params": params})
    )?;
    let mut reader = BufReader::new(&stream);
    let mut line = String::new();
    while !stop.load(Ordering::Relaxed) {
        match reader.read_line(&mut line) {
            Ok(0) => bail!("subscription closed"),
            Ok(_) => {
                let v: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
                line.clear();
                if let Some(err) = v.get("error") {
                    bail!("subscription error: {err}");
                }
                if v.get("event").is_some() && tx.send(()).is_err() {
                    return Ok(());
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                // Partial data stays in `line`; keep reading.
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;
    use std::sync::mpsc;

    fn sock(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("am-herdr-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("s.sock")
    }

    /// A fake herdr: for each connection, read one request and reply with
    /// the lines `respond` returns for it.
    fn fake_herdr(
        path: &Path,
        respond: impl Fn(&Value) -> Vec<String> + Send + 'static,
    ) -> JoinHandle<()> {
        let listener = UnixListener::bind(path).unwrap();
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                let Ok(conn) = conn else { return };
                let mut r = BufReader::new(&conn);
                let mut line = String::new();
                if r.read_line(&mut line).unwrap_or(0) == 0 {
                    continue;
                }
                let req: Value = serde_json::from_str(&line).unwrap();
                let mut w = &conn;
                for out in respond(&req) {
                    let _ = writeln!(w, "{out}");
                }
            }
        })
    }

    #[test]
    fn agent_list_parses_herdr_shape() {
        let p = sock("list");
        fake_herdr(&p, |req| {
            assert_eq!(req["method"], "agent.list");
            let id = req["id"].as_str().unwrap();
            vec![
                json!({"id": "other", "result": {}}).to_string(),
                json!({"id": id, "result": {"type": "agent_list", "agents": [
                    {"terminal_id": "t1", "agent": "claude", "agent_status": "working",
                     "workspace_id": "w1", "tab_id": "w1:t1", "pane_id": "w1:p1",
                     "focused": true, "revision": 3, "cwd": "/w",
                     "agent_session": {"source": "herdr:claude", "agent": "claude",
                                       "kind": "path", "value": "/x.jsonl"},
                     "some_future_field": 1}
                ]}})
                .to_string(),
            ]
        });
        let agents = Client::new(&p).agent_list().unwrap();
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].pane_id, "w1:p1");
        assert_eq!(agents[0].agent.as_deref(), Some("claude"));
        assert_eq!(agents[0].agent_session.as_ref().unwrap().kind, "path");
    }

    #[test]
    fn errors_are_reported() {
        let p = sock("err");
        fake_herdr(&p, |req| {
            vec![
                json!({"id": req["id"], "error": {"code": "not_found", "message": "nope"}})
                    .to_string(),
            ]
        });
        let e = Client::new(&p).agent_list().unwrap_err().to_string();
        assert!(e.contains("nope") && e.contains("not_found"), "{e}");
    }

    #[test]
    fn subscription_signals_events_then_ends_on_events_lost() {
        let p = sock("sub");
        fake_herdr(&p, |req| {
            assert_eq!(req["method"], "events.subscribe");
            let subs = req["params"]["subscriptions"].as_array().unwrap();
            assert!(subs.iter().any(|s| s["pane_id"] == "w1:p1"));
            vec![
                json!({"id": req["id"], "result": {"type": "subscription_started"}}).to_string(),
                json!({"event": "pane_agent_status_changed", "data": {"pane_id": "w1:p1"}})
                    .to_string(),
                json!({"id": req["id"], "error": {"code": "events_lost", "message": "behind"}})
                    .to_string(),
            ]
        });
        let (tx, rx) = mpsc::channel();
        let sub = Subscriber::spawn(&Client::new(&p), vec!["w1:p1".into()], tx);
        // One signal for the event, one final signal when the stream ends.
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        for _ in 0..40 {
            if !sub.is_alive() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!sub.is_alive());
    }

    #[test]
    fn missing_socket_is_an_error_not_a_panic() {
        assert!(Client::new("/nonexistent/herdr.sock").agent_list().is_err());
    }
}
