//! Harness adapters: turn each harness's session logs into [`HarnessEvent`]s.
//!
//! Adapters only parse. [`crate::session::Session`] reduces the events into
//! an agent tree. Formats are documented in `docs/formats/`.

pub mod claude;
pub mod copilot;
pub mod tail;

use chrono::{DateTime, Utc};
use serde::Serialize;

pub type Ts = DateTime<Utc>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Harness {
    ClaudeCode,
    CopilotCli,
}

impl Harness {
    /// Map herdr's agent kind (`AgentInfo.agent`) to a supported harness.
    pub fn from_herdr_kind(kind: &str) -> Option<Self> {
        match kind {
            "claude" => Some(Self::ClaudeCode),
            "copilot" => Some(Self::CopilotCli),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::CopilotCli => "Copilot CLI",
        }
    }
}

/// Which agent inside a session an event belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AgentRef {
    Root,
    /// A harness-assigned subagent id (Claude `agentId`, Copilot envelope `agentId`).
    Sub(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq)]
pub enum HarnessEvent {
    SessionMeta {
        model: Option<String>,
        cwd: Option<String>,
        version: Option<String>,
        at: Option<Ts>,
    },
    Title(String),
    Model {
        agent: AgentRef,
        model: String,
    },
    TurnStarted {
        agent: AgentRef,
        at: Option<Ts>,
    },
    TurnEnded {
        agent: AgentRef,
        at: Option<Ts>,
    },
    ToolStarted {
        agent: AgentRef,
        call_id: String,
        tool: String,
        detail: Option<String>,
        at: Option<Ts>,
    },
    ToolFinished {
        agent: AgentRef,
        call_id: String,
        ok: bool,
        /// First line of the error, for failed calls.
        error: Option<String>,
        at: Option<Ts>,
    },
    /// The prompt a subagent was given (may arrive before the subagent).
    SubagentPrompt {
        spawn_call_id: String,
        text: String,
    },
    /// A subagent's final report. Sessions ignore it for non-subagent calls.
    SubagentResult {
        spawn_call_id: String,
        text: String,
    },
    Message {
        agent: AgentRef,
        text: String,
        at: Option<Ts>,
    },
    /// Token usage for one model response. `message_id` dedupes harnesses
    /// that repeat a response's usage on several records (Claude does).
    Usage {
        agent: AgentRef,
        message_id: Option<String>,
        /// New input tokens (including cache writes).
        input_tokens: u64,
        cache_read_tokens: u64,
        output_tokens: u64,
    },
    /// A subagent was spawned or (re)described. Fields are merged: `None`
    /// never overwrites a known value.
    SubagentStarted {
        /// Id of the tool call that spawned it: the stable key in both harnesses.
        spawn_call_id: String,
        /// Harness-assigned subagent id, when known.
        agent_id: Option<String>,
        /// Who spawned it; `None` when this event can't tell (e.g. Claude meta files).
        spawned_by: Option<AgentRef>,
        agent_type: Option<String>,
        description: Option<String>,
        model: Option<String>,
        background: Option<bool>,
        at: Option<Ts>,
    },
    SubagentFinished {
        spawn_call_id: Option<String>,
        agent_id: Option<String>,
        outcome: Outcome,
        total_tokens: Option<u64>,
        tool_calls: Option<u64>,
        duration_ms: Option<u64>,
        error: Option<String>,
        at: Option<Ts>,
    },
    /// Waiting on a permission prompt (Copilot reports this per subagent).
    Blocked {
        agent: AgentRef,
        blocked: bool,
    },
}

pub fn parse_ts(v: Option<&serde_json::Value>) -> Option<Ts> {
    let s = v?.as_str()?;
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

/// Longest prompt/result text kept per subagent.
pub const TEXT_CAP: usize = 8000;

/// Keep at most `max` chars of `s`, marking the cut.
pub fn clip(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        None => s.to_string(),
        Some((i, _)) => format!("{}\n… (truncated)", &s[..i]),
    }
}

/// First line of `s`, trimmed and cut to `max` chars with an ellipsis.
pub fn one_line(s: &str, max: usize) -> String {
    let line = s
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    if line.chars().count() <= max {
        line.to_string()
    } else {
        let mut out: String = line.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// A short, human-readable summary of a tool call's input.
pub fn tool_detail(input: &serde_json::Value) -> Option<String> {
    const KEYS: &[&str] = &[
        "command",
        "file_path",
        "path",
        "pattern",
        "url",
        "query",
        "description",
        "prompt",
    ];
    let obj = input.as_object()?;
    KEYS.iter()
        .find_map(|k| obj.get(*k).and_then(|v| v.as_str()))
        .map(|s| one_line(s, 120))
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn clip_marks_truncation() {
        assert_eq!(clip("abc", 5), "abc");
        assert_eq!(clip("abcdef", 3), "abc\n… (truncated)");
    }

    #[test]
    fn one_line_truncates() {
        assert_eq!(one_line("\n  hello world\nmore", 50), "hello world");
        assert_eq!(one_line("abcdef", 4), "abc…");
    }

    #[test]
    fn tool_detail_picks_known_keys() {
        assert_eq!(
            tool_detail(&json!({"command": "cargo test\n--all"})).as_deref(),
            Some("cargo test")
        );
        assert_eq!(
            tool_detail(&json!({"file_path": "src/a.rs", "x": 1})).as_deref(),
            Some("src/a.rs")
        );
        assert_eq!(tool_detail(&json!({"x": 1})), None);
    }

    #[test]
    fn parses_timestamps() {
        let t = parse_ts(Some(&json!("2026-12-12T14:11:36.765Z"))).unwrap();
        assert_eq!(t.timestamp_millis() % 1000, 765);
        assert!(parse_ts(Some(&json!("nope"))).is_none());
    }
}
