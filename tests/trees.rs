//! M1 exit criterion: fixture sessions reduce to the expected agent trees.

use agent_monitor::harness::Harness;
use agent_monitor::monitor::{MatchKind, WatchedSession};
use agent_monitor::session::{ROOT, Status};
use std::path::PathBuf;

fn watch(harness: Harness, path: &str) -> WatchedSession {
    let mut w = WatchedSession::new(harness, PathBuf::from(path), MatchKind::Exact);
    assert!(w.poll(), "fixture produced no data");
    assert!(!w.poll(), "second poll should find nothing new");
    w
}

#[test]
fn claude_foreground_subagent() {
    let w = watch(
        Harness::ClaudeCode,
        "tests/fixtures/claude/foreground-subagent/364b3963-edea-5377-9f63-9fe0cdeb04e0.jsonl",
    );
    let s = &w.session;
    let root = s.root();
    assert_eq!(s.cwd.as_deref(), Some("/work/demo"));
    assert_eq!(s.harness_version.as_deref(), Some("2.1.346"));
    assert_eq!(root.model.as_deref(), Some("claude-opus-5-5"));
    // 54 tool_use blocks in the fixture, one of which is the Agent spawn.
    assert_eq!(root.stats.tool_calls, 53);
    assert_eq!(root.stats.tool_errors, 1);
    // Usage is deduplicated by message id (108 assistant records, 47 messages).
    assert!(root.stats.output_tokens > 0);
    assert!(root.stats.input_tokens + root.stats.output_tokens < 1_000_000);
    // The fixture was captured while this Bash call was still running.
    assert_eq!(root.current.as_ref().unwrap().label, "Bash");

    assert_eq!(s.subagent_count(), 1);
    assert_eq!(root.children, vec!["toolu_01HWPwUfhDMgXUXK9Deg5VVN"]);
    let sub = s.node(&root.children[0]).unwrap();
    assert_eq!(sub.agent_id.as_deref(), Some("a9da14814a346bc63"));
    assert_eq!(sub.agent_type.as_deref(), Some("web-fetch"));
    assert_eq!(sub.description.as_deref(), Some("Read herdr plugin docs"));
    assert_eq!(sub.model.as_deref(), Some("claude-haiku-5-5"));
    assert!(!sub.background);
    assert_eq!(sub.sub_status(), Status::Done);
    assert!(sub.current.is_none());
    assert_eq!(sub.stats.total_tokens, Some(8513));
    // Both web fetches in the subagent failed (DNS errors in the real session).
    assert_eq!(sub.stats.tool_errors, 2);
    assert!(sub.finished_at.is_some());
    assert_eq!(sub.parent.as_deref(), Some(ROOT));
}

#[test]
fn copilot_schema_derived() {
    let w = watch(
        Harness::CopilotCli,
        "tests/fixtures/copilot/schema-derived/5b0c7e2a-0000-4000-8000-000000000001/events.jsonl",
    );
    let s = &w.session;
    assert_eq!(s.cwd.as_deref(), Some("/work/demo"));
    assert_eq!(s.harness_version.as_deref(), Some("1.0.125"));
    assert_eq!(s.root().model.as_deref(), Some("claude-sonnet-5-5"));
    assert_eq!(s.root().stats.tool_calls, 3); // view + two task calls
    assert_eq!(s.root().children, vec!["call-2", "call-4"]);

    let explore = s.node("call-2").unwrap();
    assert_eq!(explore.agent_type.as_deref(), Some("Explore"));
    assert_eq!(explore.sub_status(), Status::Done);
    assert_eq!(explore.stats.total_tokens, Some(22000));
    assert_eq!(explore.children, vec!["call-5"], "nested subagent");

    let nested = s.node("call-5").unwrap();
    assert_eq!(nested.sub_status(), Status::Done);
    assert_eq!(nested.stats.tool_errors, 1);

    let general = s.node("call-4").unwrap();
    assert!(general.background);
    assert_eq!(general.sub_status(), Status::Failed);
    assert!(!general.blocked, "permission prompt cleared when it failed");
    assert_eq!(general.error.as_deref(), Some("<redacted>"));
}

#[test]
fn copilot_replay_shows_intermediate_states() {
    // Feed the fixture line by line and check states mid-stream.
    use agent_monitor::harness::copilot::parse_line;
    use agent_monitor::session::Session;
    let text = std::fs::read_to_string(
        "tests/fixtures/copilot/schema-derived/5b0c7e2a-0000-4000-8000-000000000001/events.jsonl",
    )
    .unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let mut s = Session::new(Harness::CopilotCli);
    let mut saw_blocked = false;
    let mut saw_two_working = false;
    for l in &lines {
        s.apply_all(parse_line(l));
        let working = ["call-2", "call-4"]
            .iter()
            .filter(|k| s.node(k).is_some_and(|n| n.sub_status() == Status::Working))
            .count();
        saw_two_working |= working == 2;
        saw_blocked |= s
            .node("call-4")
            .is_some_and(|n| n.sub_status() == Status::Blocked);
    }
    assert!(
        saw_two_working,
        "explore and background General run concurrently"
    );
    assert!(
        saw_blocked,
        "General waits on a permission prompt before failing"
    );
}
