//! M3: render snapshots at the design's reference sizes, from the fixture
//! sessions, with a fixed clock and UTC so they're stable on any machine.
//! Update with `INSTA_UPDATE=always cargo test --test render` and review the
//! `.snap` diffs by eye.

use agent_monitor::app::{Action, App};
use agent_monitor::harness::Harness;
use agent_monitor::monitor::{MatchKind, RootSnapshot, Snapshot, WatchedSession};
use agent_monitor::session::Status;
use agent_monitor::ui::{self, RenderCtx};
use chrono::Duration;
use ratatui::{Terminal, backend::TestBackend};
use std::path::PathBuf;

const CLAUDE: &str =
    "tests/fixtures/claude/foreground-subagent/364b3963-edea-5377-9f63-9fe0cdeb04e0.jsonl";
const COPILOT: &str =
    "tests/fixtures/copilot/schema-derived/5b0c7e2a-0000-4000-8000-000000000001/events.jsonl";
const SIZES: [(u16, u16); 6] = [(40, 8), (60, 20), (80, 24), (100, 30), (120, 40), (200, 60)];

fn fixture(harness: Harness, path: &str, label: &str) -> (Snapshot, RenderCtx) {
    let mut w = WatchedSession::new(harness, PathBuf::from(path), MatchKind::Exact);
    w.poll();
    let s = &w.session;
    // "Now" is shortly after the last thing the session logged.
    let now = s.root().updated_at.unwrap() + Duration::seconds(30);
    let snap = Snapshot {
        source: "test".into(),
        herdr_error: None,
        roots: vec![RootSnapshot {
            id: "w1:p1".into(),
            label: label.into(),
            harness: Some(harness),
            status: Status::Working,
            herdr: None,
            session_path: Some(PathBuf::from(path)),
            matched_by: Some(MatchKind::Exact),
            harness_version: s.harness_version.clone(),
            cwd: s.cwd.clone(),
            tree: Some(s.tree()),
        }],
    };
    (snap, RenderCtx::utc(now))
}

fn draw(snap: &Snapshot, app: &mut App, ctx: &RenderCtx, w: u16, h: u16) -> String {
    app.tier = Some(ui::layout::tier(w, h, None));
    let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
    t.draw(|f| ui::render(f, snap, app, ctx)).unwrap();
    let buf = t.backend().buffer();
    let mut out = String::new();
    for y in 0..h {
        let mut line = String::new();
        for x in 0..w {
            line.push_str(buf[(x, y)].symbol());
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

fn app(snap: &Snapshot) -> App {
    let mut a = App::new(Some("w1:p1".into()), false);
    a.reconcile(snap);
    a
}

#[test]
fn claude_dashboard() {
    let (snap, ctx) = fixture(Harness::ClaudeCode, CLAUDE, "claude");
    for (w, h) in SIZES {
        let out = draw(&snap, &mut app(&snap), &ctx, w, h);
        insta::assert_snapshot!(format!("claude_dashboard_{w}x{h}"), out);
    }
}

#[test]
fn copilot_dashboard() {
    let (snap, ctx) = fixture(Harness::CopilotCli, COPILOT, "copilot");
    for (w, h) in SIZES {
        let out = draw(&snap, &mut app(&snap), &ctx, w, h);
        insta::assert_snapshot!(format!("copilot_dashboard_{w}x{h}"), out);
    }
}

#[test]
fn claude_subagent_detail() {
    let (snap, ctx) = fixture(Harness::ClaudeCode, CLAUDE, "claude");
    for (w, h) in SIZES {
        let mut a = app(&snap);
        a.apply(Action::Open, &snap);
        let out = draw(&snap, &mut a, &ctx, w, h);
        insta::assert_snapshot!(format!("claude_detail_{w}x{h}"), out);
    }
}

#[test]
fn copilot_failed_subagent_detail_expanded() {
    let (snap, ctx) = fixture(Harness::CopilotCli, COPILOT, "copilot");
    for (w, h) in [(80, 24), (120, 40)] {
        let mut a = app(&snap);
        a.apply(Action::Bottom, &snap); // the failed background subagent
        a.apply(Action::Open, &snap);
        a.apply(Action::TogglePrompt, &snap);
        let out = draw(&snap, &mut a, &ctx, w, h);
        insta::assert_snapshot!(format!("copilot_failed_detail_{w}x{h}"), out);
    }
}

#[test]
fn detail_scrolls_and_stops_following() {
    let (snap, ctx) = fixture(Harness::ClaudeCode, CLAUDE, "claude");
    let mut a = app(&snap);
    a.apply(Action::SwitchFocus, &snap); // main agent: a long timeline
    a.apply(Action::Open, &snap);
    let following = draw(&snap, &mut a, &ctx, 80, 24);
    assert!(following.contains("following"), "{following}");
    a.apply(Action::PageUp, &snap);
    let scrolled = draw(&snap, &mut a, &ctx, 80, 24);
    assert!(scrolled.contains("newer (G to follow)"), "{scrolled}");
    assert_ne!(following, scrolled);
    a.apply(Action::Top, &snap);
    let top = draw(&snap, &mut a, &ctx, 80, 24);
    a.apply(Action::Up, &snap); // already at the top: no change
    assert_eq!(top, draw(&snap, &mut a, &ctx, 80, 24));
    a.apply(Action::Bottom, &snap);
    assert_eq!(following, draw(&snap, &mut a, &ctx, 80, 24));
}

/// Random terminal sizes and key presses, in the spirit of a resize drag:
/// never panics, and drawing never changes the selection.
#[test]
fn random_sizes_and_keys_never_panic_or_lose_selection() {
    use agent_monitor::app::action_for;
    use ratatui::crossterm::event::{KeyCode, KeyEvent};
    let keys = [
        KeyCode::Up,
        KeyCode::Down,
        KeyCode::Char('g'),
        KeyCode::Char('G'),
        KeyCode::PageUp,
        KeyCode::PageDown,
        KeyCode::Char('h'),
        KeyCode::Char('p'),
        KeyCode::Char('r'),
        KeyCode::Tab,
        KeyCode::Enter,
        KeyCode::Esc,
        KeyCode::Char(']'),
        KeyCode::Char('a'),
        KeyCode::Char('f'),
        KeyCode::Char('o'),
        KeyCode::Char('?'),
    ];
    let mut seed: u64 = 0x5eed;
    let mut next = |n: u64| {
        // Knuth's MMIX LCG: deterministic, no dependency.
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) % n
    };
    for (harness, path) in [
        (Harness::ClaudeCode, CLAUDE),
        (Harness::CopilotCli, COPILOT),
    ] {
        let (snap, ctx) = fixture(harness, path, "x");
        let mut a = app(&snap);
        let (mut w, mut h) = (100u16, 30u16);
        let mut opened = 0;
        for _ in 0..1500 {
            if next(3) == 0 {
                let key = keys[next(keys.len() as u64) as usize];
                if let Some(act) = action_for(KeyEvent::from(key), a.mode()) {
                    if act != Action::Quit {
                        a.apply(act, &snap);
                    }
                }
            } else if next(10) == 0 {
                w = next(230) as u16;
                h = next(75) as u16;
            } else {
                // Mostly small steps, like dragging a pane border.
                w = (w as i64 + next(7) as i64 - 3).clamp(0, 240) as u16;
                h = (h as i64 + next(5) as i64 - 2).clamp(0, 80) as u16;
            }
            opened += usize::from(a.detail.is_some());
            let before = (
                a.selected.clone(),
                a.detail.as_ref().map(|d| d.target.clone()),
            );
            a.tier = Some(ui::layout::tier(w, h, a.tier));
            let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
            t.draw(|f| ui::render(f, &snap, &a, &ctx)).unwrap();
            a.reconcile(&snap);
            let after = (
                a.selected.clone(),
                a.detail.as_ref().map(|d| d.target.clone()),
            );
            assert_eq!(before, after, "drawing at {w}x{h} changed the selection");
            if let Some(s) = &a.selected {
                assert!(a.row_keys(&snap).contains(s), "{s} is not a visible row");
            }
        }
        assert!(opened > 0, "the run should exercise the detail view");
    }
}

#[test]
fn agents_view_and_help_overlay() {
    let (snap, ctx) = fixture(Harness::CopilotCli, COPILOT, "copilot");
    let mut a = app(&snap);
    a.apply(Action::ToggleAgents, &snap);
    insta::assert_snapshot!("agents_80x24", draw(&snap, &mut a, &ctx, 80, 24));
    a.apply(Action::Back, &snap);
    a.apply(Action::Help, &snap);
    insta::assert_snapshot!("help_80x30", draw(&snap, &mut a, &ctx, 80, 30));
    insta::assert_snapshot!("help_40x8", draw(&snap, &mut a, &ctx, 40, 8));
}
