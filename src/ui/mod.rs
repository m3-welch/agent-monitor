//! Rendering. A pure function of (snapshot, app state, clock, area), so every
//! layout is testable with ratatui's `TestBackend`.
//!
//! - [`layout`] picks a size tier and panel rects.
//! - [`dashboard`] draws the main agent and the subagent list.
//! - [`detail`] draws the focused agent's detail view.

pub mod agents;
pub mod dashboard;
pub mod detail;
pub mod format;
pub mod help;
pub mod layout;
pub mod theme;

use crate::app::{App, Mode, visible_rows};
use crate::monitor::{RootSnapshot, Snapshot};
use chrono::{DateTime, FixedOffset, Local, Utc};
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

/// The clock and time zone a frame is drawn with. Injected so snapshot
/// tests don't depend on the machine they run on.
#[derive(Debug, Clone, Copy)]
pub struct RenderCtx {
    pub now: DateTime<Utc>,
    pub offset: FixedOffset,
}

impl RenderCtx {
    /// Now, in the local time zone.
    pub fn local() -> Self {
        let now = Utc::now();
        Self {
            now,
            offset: *now.with_timezone(&Local).offset(),
        }
    }

    pub fn utc(now: DateTime<Utc>) -> Self {
        Self {
            now,
            offset: FixedOffset::east_opt(0).unwrap(),
        }
    }

    /// `HH:MM:SS` in the frame's time zone.
    pub fn clock(&self, t: DateTime<Utc>) -> String {
        t.with_timezone(&self.offset).format("%H:%M:%S").to_string()
    }
}

pub fn render(frame: &mut Frame, snap: &Snapshot, app: &App, ctx: &RenderCtx) {
    let area = frame.area();
    let root = app.main_root(snap);
    let (rows, hidden) = root
        .and_then(|r| r.tree.as_ref())
        .map(|t| visible_rows(t, app.hide_done))
        .unwrap_or_default();
    let detail_node = app.detail_node(snap);
    let tier = layout::tier(area.width, area.height, app.tier);

    let Some(a) = layout::plan(area, tier, rows.len(), detail_node.is_some()) else {
        too_small(frame, area);
        return;
    };
    header_line(frame, a.header, snap, root);
    footer_line(frame, a.footer, snap, app);
    body(frame, &a, snap, app, ctx, &rows, hidden);
    if app.help {
        help::render(frame, a.body);
    }
}

fn body(
    frame: &mut Frame,
    a: &layout::Areas,
    snap: &Snapshot,
    app: &App,
    ctx: &RenderCtx,
    rows: &[crate::app::Row],
    hidden: usize,
) {
    if app.agents.is_some() {
        agents::render(frame, a.body, snap, app, ctx);
        return;
    }
    let root = app.main_root(snap);
    let detail_node = app.detail_node(snap);
    let Some(r) = root else {
        dashboard::empty_state(frame, a.body, snap);
        return;
    };
    match (detail_node, &app.detail) {
        (Some(node), Some(d)) => {
            if a.detail_in_side {
                dashboard::main_panel(frame, a.main, r, app, ctx, false);
                detail::render(frame, a.side, r, node, d, ctx);
            } else {
                detail::render(frame, a.body, r, node, d, ctx);
            }
        }
        _ => {
            dashboard::main_panel(frame, a.main, r, app, ctx, a.main_compact);
            dashboard::subagent_panel(frame, a.side, rows, hidden, app, ctx, a.list_mode);
        }
    }
}

fn too_small(frame: &mut Frame, area: Rect) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let msg = format!(
        "Agent Monitor needs ≥{}x{} (now {}x{})",
        layout::MIN_WIDTH,
        layout::MIN_HEIGHT,
        area.width,
        area.height
    );
    let y = area.y + area.height / 2;
    let line = Rect::new(area.x, y.min(area.bottom() - 1), area.width, 1);
    frame.render_widget(
        Paragraph::new(format::fit(&msg, area.width as usize)).alignment(Alignment::Center),
        line,
    );
}

fn header_line(frame: &mut Frame, area: Rect, snap: &Snapshot, root: Option<&RootSnapshot>) {
    let w = area.width as usize;
    let mut left = vec![Span::styled(" Agent Monitor", theme::bold())];
    let mut right = Vec::new();
    if let Some(r) = root {
        let mut ctx = Vec::new();
        if let Some(h) = &r.herdr {
            ctx.push(h.pane_id.clone());
        }
        if let Some(h) = r.harness {
            ctx.push(h.label().to_string());
        }
        let cwd = r
            .herdr
            .as_ref()
            .and_then(|h| h.best_cwd().map(String::from))
            .or_else(|| r.cwd.clone());
        if let Some(cwd) = cwd {
            ctx.push(format::path(&cwd, 40));
        }
        if !ctx.is_empty() {
            left.push(Span::styled(
                format!(" · {}", ctx.join(" · ")),
                theme::dim(),
            ));
        }
        if snap.roots.len() > 1 {
            let i = snap.roots.iter().position(|x| x.id == r.id).unwrap_or(0);
            right.push(Span::styled(
                format!("{}/{}  ", i + 1, snap.roots.len()),
                theme::dim(),
            ));
        }
        right.push(Span::styled(
            format!("{} {} ", theme::glyph(r.status), theme::word(r.status)),
            theme::status_style(r.status),
        ));
    } else if snap.roots.is_empty() {
        right.push(Span::styled("no agents ", theme::dim()));
    }
    let right_w: usize = right.iter().map(|s| s.width()).sum();
    let left_line = fit_spans(left, w.saturating_sub(right_w + 1));
    let left_w = left_line.width();
    let mut spans = left_line.spans;
    spans.push(Span::raw(" ".repeat(w.saturating_sub(left_w + right_w))));
    spans.extend(right);
    frame.render_widget(Paragraph::new(fit_spans(spans, w)), area);
}

fn footer_line(frame: &mut Frame, area: Rect, snap: &Snapshot, app: &App) {
    let mut spans = Vec::new();
    if let Some(msg) = &app.flash {
        spans.push(Span::styled(
            format!(" {msg} "),
            Style::default().fg(Color::Yellow),
        ));
    } else if let Some(err) = &snap.herdr_error {
        spans.push(Span::styled(
            format!(" herdr unreachable: {err} "),
            Style::default().fg(Color::Red),
        ));
    } else {
        let hints: Vec<(&str, &str)> = match app.mode() {
            Mode::Help => vec![("any key", "close help")],
            Mode::Agents => vec![
                ("↑↓", "select"),
                ("⏎", "make main"),
                ("o", "go to pane"),
                ("esc", "back"),
                ("q", "quit"),
            ],
            Mode::Detail => vec![
                ("↑↓", "scroll"),
                ("g/G", "top/bottom"),
                ("p", "prompt"),
                ("r", "result"),
                ("esc", "back"),
                ("?", "help"),
            ],
            Mode::Dashboard => {
                let hide = if app.hide_done {
                    "show done"
                } else {
                    "hide done"
                };
                let follow = if app.follow { "unfollow" } else { "follow" };
                vec![
                    ("↑↓", "select"),
                    ("⏎", "details"),
                    ("h", hide),
                    ("f", follow),
                    ("a", "agents"),
                    ("?", "help"),
                    ("q", "quit"),
                ]
            }
        };
        for (k, what) in hints {
            spans.push(Span::styled(format!(" {k}"), theme::bold()));
            spans.push(Span::styled(format!(" {what} "), theme::dim()));
        }
    }
    frame.render_widget(Paragraph::new(fit_spans(spans, area.width as usize)), area);
}

/// Truncate a run of spans to `width` columns, adding `…` if cut.
pub(crate) fn fit_spans(spans: Vec<Span<'static>>, width: usize) -> Line<'static> {
    let mut out = Vec::new();
    let mut used = 0;
    for s in spans {
        let sw = s.width();
        if used + sw <= width {
            used += sw;
            out.push(s);
        } else {
            let room = width.saturating_sub(used);
            if room > 0 {
                out.push(Span::styled(format::fit(&s.content, room), s.style));
            }
            break;
        }
    }
    Line::from(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::sample_snapshot;
    use ratatui::{Terminal, backend::TestBackend};

    fn draw(snap: &Snapshot, app: &App, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| render(f, snap, app, &RenderCtx::utc(Utc::now())))
            .unwrap();
        let buf = t.backend().buffer().clone();
        let mut s = String::new();
        for y in 0..h {
            for x in 0..w {
                s.push_str(buf[(x, y)].symbol());
            }
            s.push('\n');
        }
        s
    }

    fn app_for(snap: &Snapshot) -> App {
        let mut app = App::new(Some("w1:p1".into()), false);
        app.reconcile(snap);
        app
    }

    #[test]
    fn never_panics_at_any_size() {
        let snap = sample_snapshot();
        let app = app_for(&snap);
        let empty = Snapshot {
            source: "standalone".into(),
            herdr_error: Some("connect failed".into()),
            roots: vec![],
        };
        for w in [1, 10, 39, 40, 41, 60, 79, 80, 119, 120, 121, 200] {
            for h in [1, 5, 7, 8, 9, 12, 16, 24, 40] {
                draw(&snap, &app, w, h);
                draw(&empty, &App::default(), w, h);
            }
        }
    }

    #[test]
    fn wide_layout_shows_main_and_subagent_cards() {
        let snap = sample_snapshot();
        let out = draw(&snap, &app_for(&snap), 140, 30);
        assert!(out.contains("agent w1:p1"), "{out}");
        assert!(out.contains("Subagents 5"), "{out}");
        assert!(
            out.contains("\"task a\""),
            "cards show descriptions:\n{out}"
        );
        assert!(out.contains("▸"), "selection marker");
        // Side by side: main title and subagent title on the same row.
        let title_row = out.lines().find(|l| l.contains("agent w1:p1")).unwrap();
        assert!(title_row.contains("Subagents"), "{out}");
    }

    #[test]
    fn narrow_layout_stacks_panels() {
        let snap = sample_snapshot();
        let out = draw(&snap, &app_for(&snap), 70, 30);
        let title_row = out.lines().find(|l| l.contains("agent w1:p1")).unwrap();
        assert!(!title_row.contains("Subagents"), "{out}");
        assert!(out.contains("Subagents 5"), "{out}");
        assert!(out.contains("type-b1"), "{out}");
    }

    #[test]
    fn hide_done_updates_title_and_rows() {
        let snap = sample_snapshot();
        let mut app = app_for(&snap);
        app.apply(crate::app::Action::ToggleHideDone, &snap);
        let out = draw(&snap, &app, 140, 30);
        assert!(out.contains("Subagents 4 (1 done hidden)"), "{out}");
        // Gone from the list (the main panel's Recent still shows "↳ type-c").
        assert!(!out.contains("✓ type-c"), "{out}");
        assert!(out.contains("↳ type-c"), "{out}");
        assert!(out.contains("show done"), "footer hint flips");
    }

    #[test]
    fn medium_layout_uses_a_card_grid() {
        let snap = sample_snapshot();
        let out = draw(&snap, &app_for(&snap), 100, 40);
        // Two cards side by side on one line.
        assert!(
            out.lines()
                .any(|l| l.contains("type-a") && l.contains("type-b")),
            "{out}"
        );
    }

    #[test]
    fn short_layout_compacts_main_panel() {
        let snap = sample_snapshot();
        let out = draw(&snap, &app_for(&snap), 100, 12);
        assert!(out.contains("Subagents 5"), "{out}");
        assert!(out.contains("tools"), "{out}");
        assert!(!out.contains("Recent"), "{out}");
    }

    #[test]
    fn detail_view_replaces_side_panel_when_wide_and_body_when_narrow() {
        let snap = sample_snapshot();
        let mut app = app_for(&snap);
        app.apply(crate::app::Action::Open, &snap);
        let wide = draw(&snap, &app, 140, 30);
        assert!(wide.contains("Timeline"), "{wide}");
        assert!(wide.contains("agent w1:p1"), "main stays visible:\n{wide}");
        assert!(!wide.contains("Subagents 5"), "{wide}");
        assert!(wide.contains("esc back"), "{wide}");
        let narrow = draw(&snap, &app, 70, 30);
        assert!(narrow.contains("Timeline"), "{narrow}");
        assert!(!narrow.contains("agent w1:p1 "), "{narrow}");
    }

    #[test]
    fn focused_panel_has_thick_border() {
        let snap = sample_snapshot();
        let mut app = app_for(&snap);
        let out = draw(&snap, &app, 140, 30);
        let title = out.lines().find(|l| l.contains("Subagents")).unwrap();
        assert!(title.contains('┏'), "{out}");
        app.apply(crate::app::Action::SwitchFocus, &snap);
        let out = draw(&snap, &app, 140, 30);
        let title = out.lines().find(|l| l.contains("Subagents")).unwrap();
        assert!(title.starts_with('┏') && title.contains('┌'), "{out}");
    }

    #[test]
    fn too_small_message() {
        let snap = sample_snapshot();
        let out = draw(&snap, &app_for(&snap), 39, 10);
        assert!(out.contains("needs"), "{out}");
    }

    #[test]
    fn empty_state_and_herdr_error() {
        let snap = Snapshot {
            source: "herdr:/x".into(),
            herdr_error: Some("connect /x: refused".into()),
            roots: vec![],
        };
        let out = draw(&snap, &App::default(), 80, 20);
        assert!(out.contains("No agents found"), "{out}");
        assert!(out.contains("herdr unreachable"), "{out}");
    }

    #[test]
    fn long_lists_scroll_to_keep_selection_visible() {
        let snap = sample_snapshot();
        let mut app = app_for(&snap);
        app.apply(crate::app::Action::Bottom, &snap);
        // Narrow and short: list area only fits a few rows.
        let out = draw(&snap, &app, 60, 14);
        assert!(
            out.contains("type-d"),
            "selected last row is on screen:\n{out}"
        );
    }
}
