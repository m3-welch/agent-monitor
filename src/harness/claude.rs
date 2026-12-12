//! Claude Code transcript parser. Format: `docs/formats/claude.md`.

use super::{AgentRef, HarnessEvent, Outcome, TEXT_CAP, clip, one_line, parse_ts, tool_detail};
use serde_json::Value;
use std::path::{Path, PathBuf};

const SUBAGENT_TOOLS: &[&str] = &["Agent", "Task"];

/// Parse one transcript line. `file_agent` is who the file belongs to:
/// `Root` for `<session>.jsonl`, `Sub(id)` for `subagents/agent-<id>.jsonl`.
/// Records carrying their own `agentId` (older inline sidechain format) win.
pub fn parse_line(line: &str, file_agent: &AgentRef) -> Vec<HarnessEvent> {
    match serde_json::from_str::<Value>(line) {
        Ok(v) => parse_record(&v, file_agent),
        Err(_) => Vec::new(),
    }
}

pub fn parse_record(r: &Value, file_agent: &AgentRef) -> Vec<HarnessEvent> {
    let mut out = Vec::new();
    let at = parse_ts(r.get("timestamp"));
    let agent = match r.get("agentId").and_then(Value::as_str) {
        Some(id) => AgentRef::Sub(id.to_string()),
        None => file_agent.clone(),
    };

    // Main-transcript conversation records carry the session's cwd and version.
    if file_agent == &AgentRef::Root && r.get("uuid").is_some() {
        let s = |k: &str| r.get(k).and_then(Value::as_str).map(String::from);
        if s("cwd").is_some() || s("version").is_some() {
            out.push(HarnessEvent::SessionMeta {
                model: None,
                cwd: s("cwd"),
                version: s("version"),
                at: None,
            });
        }
    }

    match r.get("type").and_then(Value::as_str) {
        Some("ai-title") => {
            if let Some(t) = r.get("aiTitle").and_then(Value::as_str) {
                out.push(HarnessEvent::Title(one_line(t, 80)));
            }
        }
        Some("assistant") => {
            let msg = &r["message"];
            if let Some(model) = msg.get("model").and_then(Value::as_str) {
                out.push(HarnessEvent::Model {
                    agent: agent.clone(),
                    model: model.to_string(),
                });
            }
            for b in content_blocks(msg) {
                match b.get("type").and_then(Value::as_str) {
                    Some("tool_use") => {
                        out.push(tool_use(b, &agent, at));
                        if let Some(p) = spawn_prompt(b) {
                            out.push(p);
                        }
                    }
                    Some("text") => {
                        let text = b.get("text").and_then(Value::as_str).unwrap_or("");
                        if !text.trim().is_empty() {
                            out.push(HarnessEvent::Message {
                                agent: agent.clone(),
                                text: one_line(text, 200),
                                at,
                            });
                        }
                    }
                    _ => {}
                }
            }
            if let Some(u) = msg.get("usage") {
                let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
                out.push(HarnessEvent::Usage {
                    agent: agent.clone(),
                    message_id: msg.get("id").and_then(Value::as_str).map(String::from),
                    input_tokens: n("input_tokens") + n("cache_creation_input_tokens"),
                    cache_read_tokens: n("cache_read_input_tokens"),
                    output_tokens: n("output_tokens"),
                });
            }
            if msg.get("stop_reason").and_then(Value::as_str) == Some("end_turn") {
                out.push(HarnessEvent::TurnEnded { agent, at });
            }
        }
        Some("user") => {
            let msg = &r["message"];
            let mut had_tool_result = false;
            for b in content_blocks(msg) {
                if b.get("type").and_then(Value::as_str) == Some("tool_result") {
                    had_tool_result = true;
                    if let Some(id) = b.get("tool_use_id").and_then(Value::as_str) {
                        let ok = !b.get("is_error").and_then(Value::as_bool).unwrap_or(false);
                        out.push(HarnessEvent::ToolFinished {
                            agent: agent.clone(),
                            call_id: id.to_string(),
                            ok,
                            error: (!ok)
                                .then(|| one_line(&result_text(b), 200))
                                .filter(|e| !e.is_empty()),
                            at,
                        });
                        if !ok {
                            // A failed spawn call means the subagent failed. Harmless
                            // for ordinary tools: no subagent has this call id.
                            out.push(HarnessEvent::SubagentFinished {
                                spawn_call_id: Some(id.to_string()),
                                agent_id: None,
                                outcome: Outcome::Failed,
                                total_tokens: None,
                                tool_calls: None,
                                duration_ms: None,
                                error: None,
                                at,
                            });
                        }
                    }
                }
            }
            if let Some(res) = r
                .get("toolUseResult")
                .filter(|v| v.get("agentId").is_some())
            {
                let call = find_tool_use_id(msg);
                if let Some(ev) = subagent_result(res, call.clone(), at) {
                    out.push(ev);
                }
                // The subagent's report is the spawn call's tool_result text.
                let text = content_blocks(msg)
                    .find(|b| b.get("type").and_then(Value::as_str) == Some("tool_result"))
                    .map(result_text)
                    .unwrap_or_default();
                if let (Some(call), false) = (call, text.trim().is_empty()) {
                    out.push(HarnessEvent::SubagentResult {
                        spawn_call_id: call,
                        text: clip(text.trim(), TEXT_CAP),
                    });
                }
            }
            // A plain user prompt (not a tool result) starts a turn.
            if !had_tool_result && file_agent == &AgentRef::Root && agent == AgentRef::Root {
                out.push(HarnessEvent::TurnStarted { agent, at });
            }
        }
        _ => {}
    }
    out
}

fn content_blocks(msg: &Value) -> impl Iterator<Item = &Value> {
    msg.get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// Text of a `tool_result` block: a string or a list of text blocks.
fn result_text(b: &Value) -> String {
    match b.get("content") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn spawn_prompt(b: &Value) -> Option<HarnessEvent> {
    let name = b.get("name").and_then(Value::as_str)?;
    if !SUBAGENT_TOOLS.contains(&name) {
        return None;
    }
    let text = b.pointer("/input/prompt").and_then(Value::as_str)?;
    Some(HarnessEvent::SubagentPrompt {
        spawn_call_id: b.get("id").and_then(Value::as_str)?.to_string(),
        text: clip(text.trim(), TEXT_CAP),
    })
}

fn find_tool_use_id(msg: &Value) -> Option<String> {
    content_blocks(msg)
        .find_map(|b| b.get("tool_use_id").and_then(Value::as_str))
        .map(String::from)
}

fn tool_use(b: &Value, agent: &AgentRef, at: Option<super::Ts>) -> HarnessEvent {
    let id = b
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let name = b.get("name").and_then(Value::as_str).unwrap_or("?");
    let input = b.get("input").cloned().unwrap_or(Value::Null);
    if SUBAGENT_TOOLS.contains(&name) {
        let s = |k: &str| input.get(k).and_then(Value::as_str).map(String::from);
        HarnessEvent::SubagentStarted {
            spawn_call_id: id,
            agent_id: None,
            spawned_by: Some(agent.clone()),
            agent_type: s("subagent_type"),
            description: s("description"),
            model: s("model"),
            background: input.get("run_in_background").and_then(Value::as_bool),
            at,
        }
    } else {
        HarnessEvent::ToolStarted {
            agent: agent.clone(),
            call_id: id,
            tool: name.to_string(),
            detail: tool_detail(&input),
            at,
        }
    }
}

/// The parent's `toolUseResult` for a spawn. Only final statuses finish the
/// subagent: a background spawn returns early with some other status.
fn subagent_result(
    res: &Value,
    spawn_call_id: Option<String>,
    at: Option<super::Ts>,
) -> Option<HarnessEvent> {
    let outcome = match res.get("status").and_then(Value::as_str)? {
        "completed" => Outcome::Done,
        "failed" | "error" => Outcome::Failed,
        "cancelled" | "canceled" | "killed" | "interrupted" => Outcome::Cancelled,
        _ => return None,
    };
    let n = |k: &str| res.get(k).and_then(Value::as_u64);
    Some(HarnessEvent::SubagentFinished {
        spawn_call_id,
        agent_id: res.get("agentId").and_then(Value::as_str).map(String::from),
        outcome,
        total_tokens: n("totalTokens"),
        tool_calls: n("totalToolUseCount"),
        duration_ms: n("totalDurationMs"),
        error: None,
        at,
    })
}

/// Parse `agent-<id>.meta.json`.
pub fn parse_meta(agent_id: &str, meta: &Value) -> Vec<HarnessEvent> {
    let Some(call) = meta.get("toolUseId").and_then(Value::as_str) else {
        return Vec::new();
    };
    let s = |k: &str| meta.get(k).and_then(Value::as_str).map(String::from);
    let mut out = vec![HarnessEvent::SubagentStarted {
        spawn_call_id: call.to_string(),
        agent_id: Some(agent_id.to_string()),
        spawned_by: None,
        agent_type: s("agentType"),
        description: s("description"),
        model: s("model"),
        background: s("requestShape").map(|r| r == "background"),
        at: None,
    }];
    if meta.get("finished").and_then(Value::as_bool) == Some(true) {
        out.push(HarnessEvent::SubagentFinished {
            spawn_call_id: Some(call.to_string()),
            agent_id: Some(agent_id.to_string()),
            outcome: Outcome::Done,
            total_tokens: None,
            tool_calls: None,
            duration_ms: None,
            error: None,
            at: None,
        });
    }
    out
}

/// Claude Code's data root: `$CLAUDE_CONFIG_DIR` or `~/.claude`.
pub fn data_root() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".claude")))
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// `/home/user/x.y` → `-home-user-x-y`, matching Claude's project dir names.
pub fn encode_cwd(cwd: &str) -> String {
    cwd.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// Find `<session_id>.jsonl` under any project directory.
pub fn find_session_by_id(root: &Path, session_id: &str) -> Option<PathBuf> {
    let file = format!("{session_id}.jsonl");
    std::fs::read_dir(root.join("projects"))
        .ok()?
        .flatten()
        .map(|e| e.path().join(&file))
        .find(|p| p.is_file())
}

/// Most recently modified session transcript for a working directory.
pub fn newest_session_for_cwd(root: &Path, cwd: &str) -> Option<PathBuf> {
    newest_jsonl(&root.join("projects").join(encode_cwd(cwd)))
}

pub fn newest_jsonl(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "jsonl"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .max_by_key(|(t, _)| *t)
        .map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn root() -> AgentRef {
        AgentRef::Root
    }

    #[test]
    fn tool_use_and_result() {
        let a = json!({"type":"assistant","timestamp":"2026-12-12T10:00:00Z","message":{"model":"m",
            "content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"cargo test"}}]}});
        let ev = parse_record(&a, &root());
        assert!(ev.iter().any(|e| matches!(e,
            HarnessEvent::ToolStarted { tool, detail: Some(d), call_id, .. }
                if tool == "Bash" && d == "cargo test" && call_id == "t1")));

        let u = json!({"type":"user","message":{"content":[
            {"type":"tool_result","tool_use_id":"t1","is_error":true,"content":"x"}]}});
        let ev = parse_record(&u, &root());
        assert!(matches!(
            &ev[0],
            HarnessEvent::ToolFinished { ok: false, .. }
        ));
        assert!(
            !ev.iter()
                .any(|e| matches!(e, HarnessEvent::TurnStarted { .. }))
        );
    }

    #[test]
    fn agent_tool_is_a_spawn() {
        let a = json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"t2",
            "name":"Agent","input":{"subagent_type":"Explore","description":"find x",
            "prompt":"…","run_in_background":true}}]}});
        let ev = parse_record(&a, &root());
        assert_eq!(
            ev[0],
            HarnessEvent::SubagentStarted {
                spawn_call_id: "t2".into(),
                agent_id: None,
                spawned_by: Some(AgentRef::Root),
                agent_type: Some("Explore".into()),
                description: Some("find x".into()),
                model: None,
                background: Some(true),
                at: None,
            }
        );
    }

    #[test]
    fn captures_prompt_result_and_errors() {
        let a = json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"t2",
            "name":"Agent","input":{"subagent_type":"Explore","description":"d","prompt":"Find it"}}]}});
        assert!(
            parse_record(&a, &root()).contains(&HarnessEvent::SubagentPrompt {
                spawn_call_id: "t2".into(),
                text: "Find it".into()
            })
        );
        let u = json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t2",
            "content":[{"type":"text","text":"Found in src/a.rs"}]}]},
            "toolUseResult":{"status":"completed","agentId":"a1"}});
        assert!(
            parse_record(&u, &root()).contains(&HarnessEvent::SubagentResult {
                spawn_call_id: "t2".into(),
                text: "Found in src/a.rs".into()
            })
        );
        let e = json!({"type":"user","message":{"content":[{"type":"tool_result",
            "tool_use_id":"t9","is_error":true,"content":"Exit code 1\nmore"}]}});
        assert!(matches!(&parse_record(&e, &root())[0],
            HarnessEvent::ToolFinished { error: Some(m), .. } if m == "Exit code 1"));
    }

    #[test]
    fn background_launch_result_does_not_finish() {
        let u = json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t2"}]},
            "toolUseResult":{"status":"async_launched","agentId":"a1"}});
        let ev = parse_record(&u, &root());
        assert!(
            !ev.iter()
                .any(|e| matches!(e, HarnessEvent::SubagentFinished { .. }))
        );
    }

    #[test]
    fn records_with_agent_id_belong_to_that_subagent() {
        let a = json!({"type":"assistant","agentId":"a9","isSidechain":true,
            "message":{"content":[{"type":"tool_use","id":"t3","name":"Read","input":{}}]}});
        let ev = parse_record(&a, &root());
        assert!(
            matches!(&ev[0], HarnessEvent::ToolStarted { agent: AgentRef::Sub(id), .. } if id == "a9")
        );
    }

    #[test]
    fn garbage_and_unknown_types_are_ignored() {
        assert!(parse_line("{not json", &root()).is_empty());
        assert!(parse_line(r#"{"type":"data-flow-records"}"#, &root()).is_empty());
    }

    #[test]
    fn meta_file() {
        let ev = parse_meta(
            "a1",
            &json!({"toolUseId":"t2","agentType":"web-fetch","finished":true,"requestShape":"foreground"}),
        );
        assert_eq!(ev.len(), 2);
        assert!(matches!(
            &ev[0],
            HarnessEvent::SubagentStarted {
                background: Some(false),
                ..
            }
        ));
    }

    #[test]
    fn encodes_cwd_like_claude() {
        assert_eq!(
            encode_cwd("/home/user/agent-monitor"),
            "-home-user-agent-monitor"
        );
        assert_eq!(encode_cwd("/a/b.c_d"), "-a-b-c-d");
    }
}
