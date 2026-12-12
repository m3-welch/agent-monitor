//! `agent-monitor dump`: print the live agent tree (debugging aid for M1).

use crate::monitor::{RootSnapshot, Snapshot};
use crate::session::{Status, TreeNode};
use std::fmt::Write;

pub fn text(s: &Snapshot) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "source: {}", s.source);
    if let Some(e) = &s.herdr_error {
        let _ = writeln!(out, "herdr error: {e}");
    }
    if s.roots.is_empty() {
        let _ = writeln!(out, "(no agents)");
    }
    for r in &s.roots {
        root(&mut out, r);
    }
    out
}

fn root(out: &mut String, r: &RootSnapshot) {
    let harness = r.harness.map(|h| h.label()).unwrap_or("unsupported agent");
    let _ = writeln!(
        out,
        "\n{} {}  [{}]  {}",
        glyph(r.status),
        r.label,
        harness,
        status(r.status)
    );
    if let Some(h) = &r.herdr {
        let _ = writeln!(
            out,
            "  pane {}  cwd {}",
            h.pane_id,
            h.best_cwd().unwrap_or("-")
        );
    }
    match (&r.session_path, r.matched_by) {
        (Some(p), Some(m)) => {
            let _ = writeln!(out, "  log {} (matched: {m:?})", p.display());
        }
        _ => {
            let _ = writeln!(out, "  log: not found");
        }
    }
    if let Some(t) = &r.tree {
        line(out, t, 1, true);
    }
}

fn line(out: &mut String, t: &TreeNode, depth: usize, is_root: bool) {
    let n = &t.node;
    let indent = "  ".repeat(depth);
    if !is_root {
        let st = t.status.unwrap_or(Status::Unknown);
        let mut s = format!(
            "{indent}{} {}",
            glyph(st),
            n.agent_type.as_deref().unwrap_or("subagent")
        );
        if let Some(d) = &n.description {
            let _ = write!(s, " \"{d}\"");
        }
        let _ = write!(s, "  {}", status(st));
        if n.background {
            s.push_str(" (background)");
        }
        if let Some(m) = &n.model {
            let _ = write!(s, "  {m}");
        }
        let _ = writeln!(out, "{s}");
    } else if let Some(m) = &n.model {
        let _ = writeln!(out, "{indent}model {m}");
    }
    let mut stats = format!("{indent}  tools {}", n.stats.tool_calls);
    if n.stats.tool_errors > 0 {
        let _ = write!(stats, " ({} failed)", n.stats.tool_errors);
    }
    let tokens = n
        .stats
        .total_tokens
        .unwrap_or(n.stats.input_tokens + n.stats.output_tokens);
    if tokens > 0 {
        let _ = write!(stats, "  tokens {tokens}");
    }
    let _ = writeln!(out, "{stats}");
    if let Some(c) = &n.current {
        let _ = writeln!(
            out,
            "{indent}  now: {} {}",
            c.label,
            c.detail.as_deref().unwrap_or("")
        );
    }
    if let Some(e) = &n.error {
        let _ = writeln!(out, "{indent}  error: {e}");
    }
    for c in &t.children {
        line(out, c, depth + 1, false);
    }
}

fn glyph(s: Status) -> &'static str {
    match s {
        Status::Working => "●",
        Status::Blocked => "◐",
        Status::Idle => "○",
        Status::Done => "✓",
        Status::Failed => "✗",
        Status::Cancelled => "⊘",
        Status::Unknown => "?",
    }
}

fn status(s: Status) -> &'static str {
    match s {
        Status::Working => "working",
        Status::Blocked => "blocked",
        Status::Idle => "idle",
        Status::Done => "done",
        Status::Failed => "failed",
        Status::Cancelled => "cancelled",
        Status::Unknown => "unknown",
    }
}
