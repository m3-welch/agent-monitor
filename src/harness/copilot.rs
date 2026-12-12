//! Copilot CLI `events.jsonl` parser. Format: `docs/formats/copilot.md`.

use super::{AgentRef, HarnessEvent, Outcome, TEXT_CAP, clip, one_line, parse_ts, tool_detail};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub fn parse_line(line: &str) -> Vec<HarnessEvent> {
    match serde_json::from_str::<Value>(line) {
        Ok(v) => parse_event(&v),
        Err(_) => Vec::new(),
    }
}

pub fn parse_event(e: &Value) -> Vec<HarnessEvent> {
    let at = parse_ts(e.get("timestamp"));
    let d = &e["data"];
    let s = |k: &str| d.get(k).and_then(Value::as_str).map(String::from);
    // The envelope agentId marks events emitted by a subagent.
    let env_agent = e.get("agentId").and_then(Value::as_str).map(String::from);
    let agent = env_agent
        .clone()
        .map(AgentRef::Sub)
        .unwrap_or(AgentRef::Root);

    let kind = e.get("type").and_then(Value::as_str).unwrap_or("");
    let mut extra = Vec::new();
    // A spawning tool call's prompt and result belong to the subagent. The
    // session ignores these for calls that turn out not to be spawns.
    if let Some(call) = s("toolCallId") {
        if kind == "tool.execution_start" {
            if let Some(p) = d.pointer("/arguments/prompt").and_then(Value::as_str) {
                extra.push(HarnessEvent::SubagentPrompt {
                    spawn_call_id: call.clone(),
                    text: clip(p.trim(), TEXT_CAP),
                });
            }
        }
        if kind == "tool.execution_complete" {
            if let Some(r) = d.pointer("/result/content").and_then(Value::as_str) {
                if !r.trim().is_empty() {
                    extra.push(HarnessEvent::SubagentResult {
                        spawn_call_id: call,
                        text: clip(r.trim(), TEXT_CAP),
                    });
                }
            }
        }
    }

    let ev = match kind {
        "session.start" | "session.resume" => HarnessEvent::SessionMeta {
            model: s("selectedModel"),
            cwd: d
                .pointer("/context/cwd")
                .and_then(Value::as_str)
                .map(String::from),
            version: s("copilotVersion"),
            at,
        },
        "session.title_changed" => match s("title") {
            Some(t) => HarnessEvent::Title(one_line(&t, 80)),
            None => return Vec::new(),
        },
        "session.model_change" => match s("newModel").or_else(|| s("model")) {
            Some(model) => HarnessEvent::Model { agent, model },
            None => return Vec::new(),
        },
        "user.message" if env_agent.is_none() => HarnessEvent::TurnStarted { agent, at },
        "assistant.turn_start" => HarnessEvent::TurnStarted { agent, at },
        "assistant.turn_end" => HarnessEvent::TurnEnded { agent, at },
        "assistant.message" => match s("content").filter(|c| !c.trim().is_empty()) {
            Some(text) => HarnessEvent::Message {
                agent,
                text: one_line(&text, 200),
                at,
            },
            None => return Vec::new(),
        },
        "tool.execution_start" => HarnessEvent::ToolStarted {
            agent,
            call_id: s("toolCallId").unwrap_or_default(),
            tool: s("toolTitle")
                .or_else(|| s("toolName"))
                .unwrap_or_else(|| "?".into()),
            detail: d.get("arguments").and_then(tool_detail),
            at,
        },
        "tool.execution_complete" => HarnessEvent::ToolFinished {
            agent,
            call_id: s("toolCallId").unwrap_or_default(),
            ok: d.get("success").and_then(Value::as_bool).unwrap_or(true),
            error: d
                .pointer("/error/message")
                .and_then(Value::as_str)
                .map(|m| one_line(m, 200)),
            at,
        },
        t @ ("permission.requested" | "permission.completed") => HarnessEvent::Blocked {
            agent: match (&agent, s("ownerAgentId")) {
                (AgentRef::Root, Some(owner)) => AgentRef::Sub(owner),
                _ => agent,
            },
            blocked: t == "permission.requested",
        },
        "subagent.started" => {
            let Some(call) = s("toolCallId") else {
                return Vec::new();
            };
            // data.parentId is the spawning subagent; absent when the root spawned it.
            let spawned_by = Some(s("parentId").map(AgentRef::Sub).unwrap_or(AgentRef::Root));
            HarnessEvent::SubagentStarted {
                spawn_call_id: call,
                agent_id: env_agent,
                spawned_by,
                agent_type: s("agentDisplayName")
                    .or_else(|| s("agentType"))
                    .or_else(|| s("agentName")),
                description: s("agentDescription"),
                model: s("model"),
                background: s("executionMode").map(|m| m == "background"),
                at,
            }
        }
        t @ ("subagent.completed" | "subagent.failed") => {
            let n = |k: &str| d.get(k).and_then(Value::as_u64);
            let outcome = if t == "subagent.failed" {
                Outcome::Failed
            } else if d.get("cancelled").and_then(Value::as_bool) == Some(true) {
                Outcome::Cancelled
            } else {
                Outcome::Done
            };
            HarnessEvent::SubagentFinished {
                spawn_call_id: s("toolCallId"),
                agent_id: env_agent,
                outcome,
                total_tokens: n("totalTokens"),
                tool_calls: n("totalToolCalls"),
                duration_ms: n("durationMs"),
                error: s("error").map(|e| one_line(&e, 200)),
                at,
            }
        }
        _ => return extra,
    };
    let mut out = vec![ev];
    out.append(&mut extra);
    out
}

/// Copilot's data root: `$COPILOT_HOME` or `~/.copilot`.
pub fn data_root() -> Option<PathBuf> {
    std::env::var_os("COPILOT_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(|h| PathBuf::from(h).join(".copilot"))
        })
}

pub fn events_path(root: &Path, session_id: &str) -> PathBuf {
    root.join("session-state")
        .join(session_id)
        .join("events.jsonl")
}

/// All `session-state/*/events.jsonl` files with their modification times.
pub fn all_sessions(root: &Path) -> Vec<(std::time::SystemTime, PathBuf)> {
    let Ok(rd) = std::fs::read_dir(root.join("session-state")) else {
        return Vec::new();
    };
    rd.flatten()
        .map(|e| e.path().join("events.jsonl"))
        .filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p)))
        .collect()
}

/// The cwd recorded in a session's `session.start` event (first lines only).
pub fn session_cwd(events: &Path) -> Option<String> {
    use std::io::{BufRead, BufReader};
    let f = std::fs::File::open(events).ok()?;
    BufReader::new(f)
        .lines()
        .take(20)
        .map_while(Result::ok)
        .flat_map(|l| parse_line(&l))
        .find_map(|e| match e {
            HarnessEvent::SessionMeta { cwd, .. } => cwd,
            _ => None,
        })
}

/// Most recently written session whose `session.start` cwd matches.
pub fn newest_session_for_cwd(root: &Path, cwd: &str) -> Option<PathBuf> {
    let mut all = all_sessions(root);
    all.sort_by_key(|(t, _)| std::cmp::Reverse(*t));
    all.into_iter()
        .map(|(_, p)| p)
        .find(|p| session_cwd(p).as_deref() == Some(cwd))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn subagent_activity_is_attributed_by_envelope_agent_id() {
        let e = json!({"type":"tool.execution_start","agentId":"sub-a",
            "data":{"toolCallId":"c1","toolName":"grep","arguments":{"pattern":"foo"}}});
        assert_eq!(
            parse_event(&e),
            vec![HarnessEvent::ToolStarted {
                agent: AgentRef::Sub("sub-a".into()),
                call_id: "c1".into(),
                tool: "grep".into(),
                detail: Some("foo".into()),
                at: None,
            }]
        );
    }

    #[test]
    fn nested_subagent_parent() {
        let e = json!({"type":"subagent.started","agentId":"sub-c","data":{"toolCallId":"c5",
            "agentName":"explore","agentDisplayName":"Explore","agentDescription":"d",
            "parentId":"sub-a","executionMode":"sync"}});
        match &parse_event(&e)[0] {
            HarnessEvent::SubagentStarted {
                spawned_by,
                background,
                agent_type,
                ..
            } => {
                assert_eq!(spawned_by, &Some(AgentRef::Sub("sub-a".into())));
                assert_eq!(background, &Some(false));
                assert_eq!(agent_type.as_deref(), Some("Explore"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn completion_outcomes() {
        let done = json!({"type":"subagent.completed","data":{"toolCallId":"c","agentName":"x",
            "agentDisplayName":"X","cancelled":true}});
        assert!(matches!(
            parse_event(&done)[0],
            HarnessEvent::SubagentFinished {
                outcome: Outcome::Cancelled,
                ..
            }
        ));
        let failed = json!({"type":"subagent.failed","data":{"toolCallId":"c","agentName":"x",
            "agentDisplayName":"X","error":"boom\ntrace"}});
        match &parse_event(&failed)[0] {
            HarnessEvent::SubagentFinished {
                outcome: Outcome::Failed,
                error,
                ..
            } => assert_eq!(error.as_deref(), Some("boom")),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn spawn_call_prompt_and_result() {
        let start = json!({"type":"tool.execution_start","data":{"toolCallId":"c2",
            "toolName":"task","arguments":{"prompt":"Look around"}}});
        assert!(parse_event(&start).contains(&HarnessEvent::SubagentPrompt {
            spawn_call_id: "c2".into(),
            text: "Look around".into()
        }));
        let done = json!({"type":"tool.execution_complete","data":{"toolCallId":"c2",
            "success":true,"result":{"content":"Report"}}});
        assert!(parse_event(&done).contains(&HarnessEvent::SubagentResult {
            spawn_call_id: "c2".into(),
            text: "Report".into()
        }));
        let failed = json!({"type":"tool.execution_complete","data":{"toolCallId":"c3",
            "success":false,"error":{"message":"denied"}}});
        assert!(matches!(&parse_event(&failed)[0],
            HarnessEvent::ToolFinished { ok: false, error: Some(m), .. } if m == "denied"));
    }

    #[test]
    fn ignores_unknown_and_deltas() {
        assert!(parse_line(r#"{"type":"assistant.message_delta","data":{}}"#).is_empty());
        assert!(parse_line("garbage").is_empty());
    }
}
