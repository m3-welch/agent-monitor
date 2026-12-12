//! Discovers root agents, matches them to harness session logs, and keeps
//! each session's agent tree up to date.

use crate::harness::{AgentRef, Harness, claude, copilot, tail::Tailer};
use crate::herdr::{Client, HerdrAgent};
use crate::session::{Session, Status, TreeNode};
use chrono::Utc;
use serde::Serialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// Without herdr, a root whose turn has been open this long counts as idle.
const STALE_SECS: i64 = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchKind {
    /// herdr's integration reported the session id or transcript path.
    Exact,
    /// Newest session for the agent's working directory: a best guess.
    Cwd,
    /// Found by scanning recent sessions (no herdr).
    Scan,
}

/// Where harness data lives. Overridable for tests.
#[derive(Debug, Clone, Default)]
pub struct DataRoots {
    pub claude: Option<PathBuf>,
    pub copilot: Option<PathBuf>,
}

impl DataRoots {
    pub fn from_env() -> Self {
        Self {
            claude: claude::data_root(),
            copilot: copilot::data_root(),
        }
    }
}

/// A tailed session log plus its reduced tree.
pub struct WatchedSession {
    pub path: PathBuf,
    pub matched: MatchKind,
    pub session: Session,
    main: Tailer,
    /// Claude only: subagent transcripts and meta-file mtimes.
    sub_tailers: HashMap<String, Tailer>,
    meta_mtimes: HashMap<String, SystemTime>,
}

impl WatchedSession {
    pub fn new(harness: Harness, path: PathBuf, matched: MatchKind) -> Self {
        Self {
            main: Tailer::new(&path),
            path,
            matched,
            session: Session::new(harness),
            sub_tailers: HashMap::new(),
            meta_mtimes: HashMap::new(),
        }
    }

    /// Read new data. Returns true if anything changed.
    pub fn poll(&mut self) -> bool {
        let harness = self.session.harness;
        let poll = self.main.poll().unwrap_or_default();
        if poll.reset {
            *self = Self::new(harness, self.path.clone(), self.matched);
            return self.poll();
        }
        let mut changed = !poll.lines.is_empty();
        for line in &poll.lines {
            let events = match harness {
                Harness::ClaudeCode => claude::parse_line(line, &AgentRef::Root),
                Harness::CopilotCli => copilot::parse_line(line),
            };
            self.session.apply_all(events);
        }
        if harness == Harness::ClaudeCode {
            changed |= self.poll_claude_subagents();
        }
        changed
    }

    fn poll_claude_subagents(&mut self) -> bool {
        let dir = self.path.with_extension("").join("subagents");
        let Ok(rd) = std::fs::read_dir(&dir) else {
            return false;
        };
        let mut changed = false;
        let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        files.sort();
        // Meta files first so subagent cards get their type/description early.
        for p in &files {
            let Some(id) = file_agent_id(p, ".meta.json") else {
                continue;
            };
            let Some(mtime) = std::fs::metadata(p).and_then(|m| m.modified()).ok() else {
                continue;
            };
            if self.meta_mtimes.get(&id) == Some(&mtime) {
                continue;
            }
            if let Some(meta) = std::fs::read_to_string(p)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
            {
                self.session.apply_all(claude::parse_meta(&id, &meta));
                self.meta_mtimes.insert(id, mtime);
                changed = true;
            }
        }
        for p in &files {
            let Some(id) = file_agent_id(p, ".jsonl") else {
                continue;
            };
            let tailer = self
                .sub_tailers
                .entry(id.clone())
                .or_insert_with(|| Tailer::new(p));
            let poll = tailer.poll().unwrap_or_default();
            let agent = AgentRef::Sub(id);
            for line in &poll.lines {
                self.session.apply_all(claude::parse_line(line, &agent));
                changed = true;
            }
        }
        changed
    }
}

fn file_agent_id(p: &Path, suffix: &str) -> Option<String> {
    let name = p.file_name()?.to_str()?;
    name.strip_prefix("agent-")?
        .strip_suffix(suffix)
        .map(String::from)
}

/// A top-level agent: a herdr agent pane, or a session found by scanning.
pub struct RootAgent {
    pub id: String,
    pub harness: Option<Harness>,
    pub herdr: Option<HerdrAgent>,
    pub watched: Option<WatchedSession>,
    /// herdr's session reference when we located the log, to notice changes.
    located_from: Option<String>,
}

impl RootAgent {
    pub fn status(&self) -> Status {
        if let Some(h) = &self.herdr {
            return match h.agent_status.as_str() {
                "idle" => Status::Idle,
                "working" => Status::Working,
                "blocked" => Status::Blocked,
                "done" => Status::Done,
                _ => Status::Unknown,
            };
        }
        self.watched
            .as_ref()
            .map(|w| w.session.derived_root_status(Utc::now(), STALE_SECS))
            .unwrap_or(Status::Unknown)
    }

    pub fn label(&self) -> String {
        if let Some(name) = self.herdr.as_ref().and_then(|h| h.name.clone()) {
            return name;
        }
        let session = self.watched.as_ref().map(|w| &w.session);
        if let Some(t) = session.and_then(|s| s.title.clone()) {
            return t;
        }
        let cwd = self
            .herdr
            .as_ref()
            .and_then(|h| h.best_cwd().map(String::from))
            .or_else(|| session.and_then(|s| s.cwd.clone()));
        if let Some(cwd) = cwd {
            let name = Path::new(&cwd).file_name().and_then(|n| n.to_str());
            return name.unwrap_or(&cwd).to_string();
        }
        self.id.clone()
    }
}

pub enum Source {
    Herdr(Client),
    /// Scan for sessions modified within this window.
    Standalone {
        within: Duration,
    },
}

pub struct Monitor {
    pub source: Source,
    pub roots: Vec<RootAgent>,
    pub data: DataRoots,
    /// Last herdr error, shown in the UI; `None` when connected.
    pub herdr_error: Option<String>,
    /// Our own pane, excluded from the agent list.
    pub own_pane: Option<String>,
}

impl Monitor {
    pub fn new(source: Source, data: DataRoots) -> Self {
        Self {
            source,
            roots: Vec::new(),
            data,
            herdr_error: None,
            own_pane: None,
        }
    }

    /// Re-read root agents and poll every session. Returns true if anything changed.
    pub fn refresh(&mut self) -> bool {
        let mut changed = match &self.source {
            Source::Herdr(client) => match client.agent_list() {
                Ok(agents) => {
                    let was_err = self.herdr_error.take().is_some();
                    self.sync_herdr(agents) | was_err
                }
                Err(e) => {
                    let msg = format!("{e:#}");
                    let changed = self.herdr_error.as_deref() != Some(&msg);
                    self.herdr_error = Some(msg);
                    changed
                }
            },
            Source::Standalone { within } => {
                let within = *within;
                self.sync_scan(within)
            }
        };
        for r in &mut self.roots {
            if let Some(w) = &mut r.watched {
                changed |= w.poll();
            }
        }
        changed
    }

    pub fn herdr_pane_ids(&self) -> Vec<String> {
        self.roots
            .iter()
            .filter_map(|r| r.herdr.as_ref().map(|h| h.pane_id.clone()))
            .collect()
    }

    fn sync_herdr(&mut self, agents: Vec<HerdrAgent>) -> bool {
        let mut changed = false;
        let mut old: HashMap<String, RootAgent> =
            self.roots.drain(..).map(|r| (r.id.clone(), r)).collect();
        if old.len() != agents.len() {
            changed = true;
        }
        for a in agents {
            if self.own_pane.as_deref() == Some(a.pane_id.as_str()) {
                continue;
            }
            let harness = a.agent.as_deref().and_then(Harness::from_herdr_kind);
            let session_ref = a
                .agent_session
                .as_ref()
                .map(|s| format!("{}:{}", s.kind, s.value));
            let mut root = old.remove(&a.pane_id).unwrap_or_else(|| {
                changed = true;
                RootAgent {
                    id: a.pane_id.clone(),
                    harness,
                    herdr: None,
                    watched: None,
                    located_from: None,
                }
            });
            if root.herdr.as_ref() != Some(&a) {
                changed = true;
            }
            // Re-locate when the harness changes, herdr reports a new session,
            // or the match was only a cwd guess (a newer session may exist).
            let relocate = root.harness != harness
                || root.watched.is_none()
                || root.located_from != session_ref
                || root
                    .watched
                    .as_ref()
                    .is_some_and(|w| w.matched == MatchKind::Cwd);
            root.harness = harness;
            if relocate {
                let found = harness.and_then(|h| locate(h, &a, &self.data).map(|f| (h, f)));
                let same = matches!((&found, &root.watched),
                    (Some((_, (p, _))), Some(w)) if &w.path == p);
                if !same {
                    root.watched = found.map(|(h, (p, m))| WatchedSession::new(h, p, m));
                    changed = true;
                }
                root.located_from = session_ref;
            }
            root.herdr = Some(a);
            self.roots.push(root);
        }
        changed
    }

    fn sync_scan(&mut self, within: Duration) -> bool {
        let cutoff = SystemTime::now()
            .checked_sub(within)
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let mut found = scan_sessions(&self.data, cutoff);
        found.sort_by_key(|(t, _, _)| std::cmp::Reverse(*t));
        let mut changed = false;
        let mut old: HashMap<String, RootAgent> =
            self.roots.drain(..).map(|r| (r.id.clone(), r)).collect();
        for (_, harness, path) in found {
            let id = path.display().to_string();
            let root = old.remove(&id).unwrap_or_else(|| {
                changed = true;
                RootAgent {
                    id,
                    harness: Some(harness),
                    herdr: None,
                    watched: Some(WatchedSession::new(harness, path, MatchKind::Scan)),
                    located_from: None,
                }
            });
            self.roots.push(root);
        }
        changed | !old.is_empty()
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            source: match &self.source {
                Source::Herdr(c) => format!("herdr:{}", c.path().display()),
                Source::Standalone { .. } => "standalone".into(),
            },
            herdr_error: self.herdr_error.clone(),
            roots: self
                .roots
                .iter()
                .map(|r| RootSnapshot {
                    id: r.id.clone(),
                    label: r.label(),
                    harness: r.harness,
                    status: r.status(),
                    herdr: r.herdr.clone(),
                    session_path: r.watched.as_ref().map(|w| w.path.clone()),
                    matched_by: r.watched.as_ref().map(|w| w.matched),
                    harness_version: r
                        .watched
                        .as_ref()
                        .and_then(|w| w.session.harness_version.clone()),
                    cwd: r.watched.as_ref().and_then(|w| w.session.cwd.clone()),
                    tree: r.watched.as_ref().map(|w| w.session.tree()),
                })
                .collect(),
        }
    }
}

/// Run the monitor on a background thread. It sends a fresh [`Snapshot`]
/// whenever something changes, refreshing on herdr events or every `tick`.
/// The thread stops when the receiver is dropped.
pub fn spawn_worker(mut m: Monitor, tick: Duration) -> std::sync::mpsc::Receiver<Snapshot> {
    use std::sync::mpsc;
    let (out_tx, out_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let (sig_tx, sig_rx) = mpsc::channel();
        let mut sub: Option<crate::herdr::Subscriber> = None;
        let mut first = true;
        loop {
            if m.refresh() || first {
                first = false;
                if out_tx.send(m.snapshot()).is_err() {
                    return;
                }
            }
            if let Source::Herdr(client) = &m.source {
                let panes = m.herdr_pane_ids();
                if sub
                    .as_ref()
                    .is_none_or(|s| !s.is_alive() || s.pane_ids != panes)
                {
                    sub = Some(crate::herdr::Subscriber::spawn(
                        client,
                        panes,
                        sig_tx.clone(),
                    ));
                }
            }
            let _ = sig_rx.recv_timeout(tick);
            while sig_rx.try_recv().is_ok() {}
        }
    });
    out_rx
}

/// Find the session log for a herdr agent.
pub fn locate(h: Harness, a: &HerdrAgent, data: &DataRoots) -> Option<(PathBuf, MatchKind)> {
    let sref = a.agent_session.as_ref();
    match h {
        Harness::ClaudeCode => {
            let root = data.claude.as_ref()?;
            if let Some(s) = sref {
                let exact = match s.kind.as_str() {
                    "path" => Some(PathBuf::from(&s.value)).filter(|p| p.is_file()),
                    _ => claude::find_session_by_id(root, &s.value),
                };
                if let Some(p) = exact {
                    return Some((p, MatchKind::Exact));
                }
            }
            claude::newest_session_for_cwd(root, a.best_cwd()?).map(|p| (p, MatchKind::Cwd))
        }
        Harness::CopilotCli => {
            let root = data.copilot.as_ref()?;
            if let Some(s) = sref {
                let p = match s.kind.as_str() {
                    "path" if Path::new(&s.value).is_dir() => {
                        Path::new(&s.value).join("events.jsonl")
                    }
                    "path" => PathBuf::from(&s.value),
                    _ => copilot::events_path(root, &s.value),
                };
                if p.is_file() {
                    return Some((p, MatchKind::Exact));
                }
            }
            copilot::newest_session_for_cwd(root, a.best_cwd()?).map(|p| (p, MatchKind::Cwd))
        }
    }
}

/// Recently modified sessions of both harnesses.
fn scan_sessions(data: &DataRoots, cutoff: SystemTime) -> Vec<(SystemTime, Harness, PathBuf)> {
    let mut out = Vec::new();
    if let Some(root) = &data.claude {
        if let Ok(projects) = std::fs::read_dir(root.join("projects")) {
            for proj in projects.flatten() {
                let Ok(files) = std::fs::read_dir(proj.path()) else {
                    continue;
                };
                for f in files.flatten() {
                    let p = f.path();
                    if p.extension().is_some_and(|x| x == "jsonl") {
                        if let Some(t) = f.metadata().ok().and_then(|m| m.modified().ok()) {
                            if t >= cutoff {
                                out.push((t, Harness::ClaudeCode, p));
                            }
                        }
                    }
                }
            }
        }
    }
    if let Some(root) = &data.copilot {
        for (t, p) in copilot::all_sessions(root) {
            if t >= cutoff {
                out.push((t, Harness::CopilotCli, p));
            }
        }
    }
    out
}

#[derive(Debug, Serialize)]
pub struct Snapshot {
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub herdr_error: Option<String>,
    pub roots: Vec<RootSnapshot>,
}

#[derive(Debug, Serialize)]
pub struct RootSnapshot {
    pub id: String,
    pub label: String,
    pub harness: Option<Harness>,
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub herdr: Option<HerdrAgent>,
    pub session_path: Option<PathBuf>,
    pub matched_by: Option<MatchKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub harness_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    pub tree: Option<TreeNode>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::herdr::AgentSession;

    /// A scratch directory, removed when the test ends.
    struct Scratch(PathBuf);

    impl std::ops::Deref for Scratch {
        type Target = Path;
        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tmpdir(name: &str) -> Scratch {
        let d = std::env::temp_dir().join(format!("am-mon-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Scratch(d)
    }

    fn agent(kind: &str, cwd: &str, session: Option<(&str, &str)>) -> HerdrAgent {
        HerdrAgent {
            pane_id: "w1:p1".into(),
            agent: Some(kind.into()),
            agent_status: "working".into(),
            cwd: Some(cwd.into()),
            agent_session: session.map(|(k, v)| AgentSession {
                source: format!("herdr:{kind}"),
                agent: kind.into(),
                kind: k.into(),
                value: v.into(),
            }),
            ..Default::default()
        }
    }

    #[test]
    fn locate_claude_exact_then_cwd_fallback() {
        let root = tmpdir("claude");
        let proj = root.join("projects").join("-work-demo");
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::write(proj.join("s1.jsonl"), "").unwrap();
        let data = DataRoots {
            claude: Some(root.to_path_buf()),
            copilot: None,
        };

        let by_id = locate(
            Harness::ClaudeCode,
            &agent("claude", "/x", Some(("id", "s1"))),
            &data,
        );
        assert_eq!(by_id, Some((proj.join("s1.jsonl"), MatchKind::Exact)));

        let by_cwd = locate(
            Harness::ClaudeCode,
            &agent("claude", "/work/demo", None),
            &data,
        );
        assert_eq!(by_cwd, Some((proj.join("s1.jsonl"), MatchKind::Cwd)));

        assert_eq!(
            locate(Harness::ClaudeCode, &agent("claude", "/nope", None), &data),
            None
        );
    }

    #[test]
    fn locate_copilot_by_id_and_cwd() {
        let root = tmpdir("copilot");
        let sess = root.join("session-state").join("abc");
        std::fs::create_dir_all(&sess).unwrap();
        std::fs::write(
            sess.join("events.jsonl"),
            r#"{"type":"session.start","data":{"sessionId":"abc","context":{"cwd":"/work/demo"}}}"#,
        )
        .unwrap();
        let data = DataRoots {
            claude: None,
            copilot: Some(root.to_path_buf()),
        };
        let ev = sess.join("events.jsonl");
        assert_eq!(
            locate(
                Harness::CopilotCli,
                &agent("copilot", "/x", Some(("id", "abc"))),
                &data
            ),
            Some((ev.clone(), MatchKind::Exact))
        );
        assert_eq!(
            locate(
                Harness::CopilotCli,
                &agent("copilot", "/work/demo", None),
                &data
            ),
            Some((ev, MatchKind::Cwd))
        );
    }

    #[test]
    fn watched_claude_session_reads_subagent_files_incrementally() {
        let root = tmpdir("watch");
        let main = root.join("s.jsonl");
        let sub = root.join("s").join("subagents");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(&main, concat!(
            r#"{"type":"assistant","timestamp":"2026-01-01T00:00:00Z","message":{"content":[{"type":"tool_use","id":"t1","name":"Agent","input":{"subagent_type":"Explore","description":"look"}}]}}"#,
            "\n"
        )).unwrap();
        let mut w = WatchedSession::new(Harness::ClaudeCode, main.clone(), MatchKind::Exact);
        assert!(w.poll());
        assert_eq!(w.session.subagent_count(), 1);
        assert_eq!(w.session.node("t1").unwrap().sub_status(), Status::Working);

        std::fs::write(
            sub.join("agent-a1.meta.json"),
            r#"{"toolUseId":"t1","finished":false}"#,
        )
        .unwrap();
        std::fs::write(sub.join("agent-a1.jsonl"), concat!(
            r#"{"type":"assistant","agentId":"a1","message":{"content":[{"type":"tool_use","id":"t2","name":"Grep","input":{"pattern":"x"}}]}}"#,
            "\n"
        )).unwrap();
        assert!(w.poll());
        let n = w.session.node("t1").unwrap();
        assert_eq!(n.agent_id.as_deref(), Some("a1"));
        assert_eq!(n.current.as_ref().unwrap().label, "Grep");
        assert!(!w.poll(), "nothing new");
    }
}
