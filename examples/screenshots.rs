//! Renders the README screenshots from a made-up demo session.
//!
//! ```bash
//! cargo run --example screenshots -- docs/screenshots   # writes *.html
//! node scripts/screenshots.js docs/screenshots          # *.html -> *.png
//! rm docs/screenshots/*.html
//! ```
//!
//! Everything shown is invented; no real session is read.

use agent_monitor::app::{Action, App};
use agent_monitor::harness::{AgentRef, Harness, HarnessEvent as E, Outcome};
use agent_monitor::monitor::{MatchKind, RootSnapshot, Snapshot};
use agent_monitor::session::{Session, Status};
use agent_monitor::ui::{self, RenderCtx};
use chrono::{DateTime, Duration, Utc};
use ratatui::{
    Terminal,
    backend::TestBackend,
    style::{Color, Modifier},
};
use std::{fmt::Write as _, fs, path::PathBuf};

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or("docs/screenshots".into()));
    fs::create_dir_all(&out).unwrap();
    let now: DateTime<Utc> = "2026-12-12T15:04:30Z".parse().unwrap();
    let snap = demo(now);
    let ctx = RenderCtx::utc(now);

    let scene = |name: &str, w: u16, h: u16, keys: &[Action]| {
        let mut app = App::new(Some("w1:p1".into()), false);
        app.reconcile(&snap);
        for &k in keys {
            app.apply(k, &snap);
        }
        app.tier = Some(ui::layout::tier(w, h, None));
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        // Draw twice: the detail view learns its page size on the first frame.
        t.draw(|f| ui::render(f, &snap, &app, &ctx)).unwrap();
        t.draw(|f| ui::render(f, &snap, &app, &ctx)).unwrap();
        fs::write(out.join(format!("{name}.html")), html(t.backend())).unwrap();
        println!("{name} {w}x{h}");
    };
    scene("wide", 150, 34, &[Action::Down, Action::Down]);
    scene(
        "detail",
        150,
        34,
        &[
            Action::Down,
            Action::Down,
            Action::Open,
            Action::TogglePrompt,
        ],
    );
    scene("medium", 100, 40, &[Action::Down, Action::Down]);
    scene("narrow", 64, 24, &[Action::Down, Action::Down]);
}

fn demo(now: DateTime<Utc>) -> Snapshot {
    let t = |secs_ago: i64| Some(now - Duration::seconds(secs_ago));
    let root = AgentRef::Root;
    let sub = |id: &str| AgentRef::Sub(id.into());
    let mut s = Session::new(Harness::ClaudeCode);
    let mut ev = vec![
        E::SessionMeta {
            model: Some("claude-opus-5-5".into()),
            cwd: Some("/home/dev/src/acme-api".into()),
            version: Some("2.1.346".into()),
            at: t(600),
        },
        E::Title("Move sessions to signed cookies".into()),
        E::TurnStarted {
            agent: root.clone(),
            at: t(600),
        },
    ];
    // Main agent: a run of finished tools, then one in flight.
    let main_tools = [
        ("Read", "src/auth/session.rs", 560),
        ("Grep", "SessionStore", 540),
        ("Read", "src/auth/middleware.rs", 520),
        ("Edit", "src/auth/session.rs", 300),
        ("Bash", "cargo check", 280),
        ("Edit", "src/auth/cookie.rs", 200),
        ("Bash", "cargo clippy -- -D warnings", 150),
        ("Read", "migrations/0042_sessions.sql", 90),
        ("Edit", "src/routes/login.rs", 40),
    ];
    for (i, (tool, detail, ago)) in main_tools.iter().enumerate() {
        let id = format!("m{i}");
        ev.push(E::ToolStarted {
            agent: root.clone(),
            call_id: id.clone(),
            tool: tool.to_string(),
            detail: Some(detail.to_string()),
            at: t(*ago),
        });
        ev.push(E::ToolFinished {
            agent: root.clone(),
            call_id: id,
            ok: *tool != "Bash" || *ago != 280,
            error: (*tool == "Bash" && *ago == 280)
                .then(|| "error[E0432]: unresolved import `crate::auth::Store`".into()),
            at: t(ago - 3),
        });
    }
    ev.push(E::Message {
        agent: root.clone(),
        text: "Cookie signing is in; running the auth tests while the reviewer looks at it.".into(),
        at: t(30),
    });
    ev.push(E::ToolStarted {
        agent: root.clone(),
        call_id: "m-run".into(),
        tool: "Bash".into(),
        detail: Some("cargo test auth::".into()),
        at: t(12),
    });
    ev.push(E::Usage {
        agent: root.clone(),
        message_id: Some("u1".into()),
        input_tokens: 48_000,
        cache_read_tokens: 0,
        output_tokens: 14_200,
    });

    // Subagents.
    let spawn = |ev: &mut Vec<E>,
                 call: &str,
                 id: &str,
                 by: AgentRef,
                 ty: &str,
                 desc: &str,
                 model: &str,
                 bg: bool,
                 ago: i64,
                 prompt: &str| {
        ev.push(E::SubagentPrompt {
            spawn_call_id: call.into(),
            text: prompt.into(),
        });
        ev.push(E::SubagentStarted {
            spawn_call_id: call.into(),
            agent_id: Some(id.into()),
            spawned_by: Some(by),
            agent_type: Some(ty.into()),
            description: Some(desc.into()),
            model: Some(model.into()),
            background: Some(bg),
            at: t(ago),
        });
    };
    let tool = |ev: &mut Vec<E>,
                a: AgentRef,
                call: &str,
                name: &str,
                detail: &str,
                ago: i64,
                done: Option<Result<(), &str>>| {
        ev.push(E::ToolStarted {
            agent: a.clone(),
            call_id: call.into(),
            tool: name.into(),
            detail: Some(detail.into()),
            at: t(ago),
        });
        if let Some(r) = done {
            ev.push(E::ToolFinished {
                agent: a,
                call_id: call.into(),
                ok: r.is_ok(),
                error: r.err().map(String::from),
                at: t(ago - 2),
            });
        }
    };

    spawn(
        &mut ev,
        "s1",
        "a1",
        root.clone(),
        "Explore",
        "Find every session read",
        "claude-haiku-5-5",
        false,
        580,
        "List every place that reads or writes the session store, with file and line.",
    );
    tool(
        &mut ev,
        sub("a1"),
        "a1-1",
        "Grep",
        "session_store",
        575,
        Some(Ok(())),
    );
    tool(
        &mut ev,
        sub("a1"),
        "a1-2",
        "Read",
        "src/auth/middleware.rs",
        570,
        Some(Ok(())),
    );
    ev.push(E::SubagentResult {
        spawn_call_id: "s1".into(),
        text: "7 call sites: middleware.rs:41, login.rs:88, logout.rs:12, ...".into(),
    });
    ev.push(E::SubagentFinished {
        spawn_call_id: Some("s1".into()),
        agent_id: Some("a1".into()),
        outcome: Outcome::Done,
        total_tokens: Some(21_800),
        tool_calls: Some(9),
        duration_ms: Some(48_000),
        error: None,
        at: t(532),
    });

    spawn(
        &mut ev,
        "s2",
        "a2",
        root.clone(),
        "test-writer",
        "Cover cookie expiry",
        "claude-sonnet-5-5",
        false,
        240,
        "Write tests for signed-cookie sessions in src/auth/cookie.rs.\n\nCover: expiry at the boundary, a tampered signature, key rotation (old key still verifies for 24h), and a missing cookie. Use the existing test helpers in tests/common/mod.rs; don't add new dependencies.\n\nRun the tests and report which pass.",
    );
    tool(
        &mut ev,
        sub("a2"),
        "a2-1",
        "Read",
        "src/auth/cookie.rs",
        235,
        Some(Ok(())),
    );
    tool(
        &mut ev,
        sub("a2"),
        "a2-2",
        "Read",
        "tests/common/mod.rs",
        228,
        Some(Ok(())),
    );
    tool(
        &mut ev,
        sub("a2"),
        "a2-3",
        "Write",
        "tests/cookie_expiry.rs",
        180,
        Some(Ok(())),
    );
    tool(
        &mut ev,
        sub("a2"),
        "a2-4",
        "Bash",
        "cargo test --test cookie_expiry",
        150,
        Some(Err(
            "test tampered_signature_is_rejected ... FAILED (expected 401, got 500)",
        )),
    );
    tool(
        &mut ev,
        sub("a2"),
        "a2-5",
        "Read",
        "src/auth/cookie.rs",
        120,
        Some(Ok(())),
    );
    tool(
        &mut ev,
        sub("a2"),
        "a2-6",
        "Edit",
        "tests/cookie_expiry.rs",
        95,
        Some(Ok(())),
    );
    tool(
        &mut ev,
        sub("a2"),
        "a2-7",
        "Bash",
        "cargo test --test cookie_expiry",
        70,
        Some(Ok(())),
    );
    ev.push(E::Message {
        agent: sub("a2"),
        text: "4/4 pass. Checking fixtures for key rotation.".into(),
        at: t(60),
    });
    spawn(
        &mut ev,
        "s4",
        "a4",
        sub("a2"),
        "Explore",
        "Find key-rotation fixtures",
        "claude-haiku-5-5",
        false,
        55,
        "Find test fixtures that set up signing keys.",
    );
    tool(
        &mut ev,
        sub("a4"),
        "a4-1",
        "Grep",
        "SIGNING_KEY tests/",
        20,
        None,
    );

    spawn(
        &mut ev,
        "s3",
        "a3",
        root.clone(),
        "code-reviewer",
        "Review the cookie change",
        "claude-opus-5-5",
        true,
        110,
        "Review the diff for src/auth/ for security problems.",
    );
    tool(
        &mut ev,
        sub("a3"),
        "a3-1",
        "Bash",
        "git diff main -- src/auth",
        100,
        Some(Ok(())),
    );
    tool(
        &mut ev,
        sub("a3"),
        "a3-2",
        "Read",
        "src/auth/cookie.rs",
        80,
        None,
    );

    spawn(
        &mut ev,
        "s5",
        "a5",
        root.clone(),
        "web-fetch",
        "Read the RFC 6265 notes",
        "claude-haiku-5-5",
        false,
        400,
        "Summarise RFC 6265 guidance on cookie attributes.",
    );
    tool(
        &mut ev,
        sub("a5"),
        "a5-1",
        "WebFetch",
        "https://www.rfc-editor.org/rfc/rfc6265",
        395,
        Some(Err("host not on the allowlist")),
    );
    ev.push(E::SubagentFinished {
        spawn_call_id: Some("s5".into()),
        agent_id: Some("a5".into()),
        outcome: Outcome::Failed,
        total_tokens: Some(3_100),
        tool_calls: Some(1),
        duration_ms: Some(9_000),
        error: Some("WebFetch failed: host not on the allowlist".into()),
        at: t(390),
    });

    // Real logs are chronological; replay the demo that way too. Events
    // without a time keep the time of the event before them.
    let mut last = now - Duration::hours(1);
    let mut timed: Vec<_> = ev
        .into_iter()
        .map(|e| {
            last = event_time(&e).unwrap_or(last);
            (last, e)
        })
        .collect();
    timed.sort_by_key(|(t, _)| *t);
    s.apply_all(timed.into_iter().map(|(_, e)| e));
    Snapshot {
        source: "demo".into(),
        herdr_error: None,
        roots: vec![RootSnapshot {
            id: "w1:p1".into(),
            label: "Move sessions to signed cookies".into(),
            harness: Some(Harness::ClaudeCode),
            status: Status::Working,
            herdr: None,
            session_path: Some(
                "/home/dev/.claude/projects/-home-dev-src-acme-api/5f1c2e9a.jsonl".into(),
            ),
            matched_by: Some(MatchKind::Exact),
            harness_version: s.harness_version.clone(),
            cwd: s.cwd.clone(),
            tree: Some(s.tree()),
        }],
    }
}

fn event_time(e: &E) -> Option<DateTime<Utc>> {
    match e {
        E::SessionMeta { at, .. }
        | E::TurnStarted { at, .. }
        | E::TurnEnded { at, .. }
        | E::ToolStarted { at, .. }
        | E::ToolFinished { at, .. }
        | E::Message { at, .. }
        | E::SubagentStarted { at, .. }
        | E::SubagentFinished { at, .. } => *at,
        _ => None,
    }
}

/// A terminal-ish palette (dark background) for the 16 named colours.
fn css(c: Color, fg: bool) -> &'static str {
    match c {
        Color::Reset => {
            if fg {
                "#d4d4d8"
            } else {
                "#18181b"
            }
        }
        Color::Black => "#18181b",
        Color::Red | Color::LightRed => "#f87171",
        Color::Green | Color::LightGreen => "#4ade80",
        Color::Yellow | Color::LightYellow => "#facc15",
        Color::Blue | Color::LightBlue => "#60a5fa",
        Color::Magenta | Color::LightMagenta => "#c084fc",
        Color::Cyan | Color::LightCyan => "#22d3ee",
        Color::Gray => "#a1a1aa",
        Color::DarkGray => "#71717a",
        Color::White => "#fafafa",
        _ => "#d4d4d8",
    }
}

fn html(b: &TestBackend) -> String {
    let buf = b.buffer();
    let area = buf.area;
    let mut body = String::new();
    for y in 0..area.height {
        let mut run_style = String::new();
        let mut run = String::new();
        let flush = |body: &mut String, style: &str, text: &mut String| {
            if !text.is_empty() {
                let _ = write!(body, "<span style=\"{style}\">{}</span>", esc(text));
                text.clear();
            }
        };
        for x in 0..area.width {
            let cell = &buf[(x, y)];
            let (mut fg, mut bg) = (css(cell.fg, true), css(cell.bg, false));
            if cell.modifier.contains(Modifier::REVERSED) {
                std::mem::swap(&mut fg, &mut bg);
                if fg == "#18181b" {
                    fg = "#18181b";
                    bg = "#d4d4d8";
                }
            }
            let mut style = format!("color:{fg};background:{bg}");
            if cell.modifier.contains(Modifier::BOLD) {
                style.push_str(";font-weight:bold");
            }
            if style != run_style {
                flush(&mut body, &run_style, &mut run);
                run_style = style;
            }
            run.push_str(cell.symbol());
        }
        flush(&mut body, &run_style, &mut run);
        body.push('\n');
    }
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><style>\
         body{{margin:0;background:#18181b}}\
         pre{{margin:0;padding:14px 16px;font:14px/1.14 'DejaVu Sans Mono',monospace;\
         background:#18181b;display:inline-block}}</style></head>\
         <body><pre>{body}</pre></body></html>"
    )
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
