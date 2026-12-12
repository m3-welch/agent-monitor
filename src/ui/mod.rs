//! Dashboard rendering. Pure function of (snapshot, app state, clock, area),
//! so every layout is testable with ratatui's `TestBackend`.

pub mod format;
pub mod layout;
pub mod theme;

use crate::app::{App, Row, visible_rows};
use crate::monitor::{MatchKind, RootSnapshot, Snapshot};
use crate::session::{ActivityKind, Node, Status};
use chrono::{DateTime, Local, Utc};
use layout::{Plan, plan};
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, Paragraph, Wrap},
};

pub fn render(frame: &mut Frame, snap: &Snapshot, app: &App, now: DateTime<Utc>) {
    let area = frame.area();
    let root = app.main_root(snap);
    let (rows, hidden) = root
        .and_then(|r| r.tree.as_ref())
        .map(|t| visible_rows(t, app.hide_done))
        .unwrap_or_default();

    match plan(area, rows.len()) {
        Plan::TooSmall => too_small(frame, area),
        Plan::Panels {
            header,
            main,
            subagents,
            footer,
            side_by_side,
        } => {
            header_line(frame, header, snap, root, now);
            match root {
                Some(r) => {
                    main_panel(frame, main, r, now);
                    subagent_panel(frame, subagents, &rows, hidden, app, now, side_by_side);
                }
                None => empty_state(frame, main.union(subagents), snap),
            }
            footer_line(frame, footer, snap, app);
        }
    }
}

fn too_small(frame: &mut Frame, area: Rect) {
    let msg = format!(
        "Agent Monitor needs ≥{}x{} (now {}x{})",
        layout::MIN_WIDTH,
        layout::MIN_HEIGHT,
        area.width,
        area.height
    );
    let y = area.y + area.height / 2;
    let line = Rect::new(
        area.x,
        y.min(area.bottom().saturating_sub(1)),
        area.width,
        1.min(area.height),
    );
    frame.render_widget(
        Paragraph::new(format::fit(&msg, area.width as usize)).alignment(Alignment::Center),
        line,
    );
}

fn header_line(
    frame: &mut Frame,
    area: Rect,
    snap: &Snapshot,
    root: Option<&RootSnapshot>,
    _now: DateTime<Utc>,
) {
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
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn footer_line(frame: &mut Frame, area: Rect, snap: &Snapshot, app: &App) {
    let mut spans = Vec::new();
    if let Some(err) = &snap.herdr_error {
        spans.push(Span::styled(
            format!(" herdr unreachable: {err} "),
            Style::default().fg(Color::Red),
        ));
    } else {
        let hide = if app.hide_done {
            "show done"
        } else {
            "hide done"
        };
        let mut hints = vec![("↑↓", "select"), ("h", hide)];
        if snap.roots.len() > 1 {
            hints.push(("[ ]", "main agent"));
        }
        hints.push(("q", "quit"));
        for (k, what) in hints {
            spans.push(Span::styled(format!(" {k}"), theme::bold()));
            spans.push(Span::styled(format!(" {what} "), theme::dim()));
        }
    }
    frame.render_widget(Paragraph::new(fit_spans(spans, area.width as usize)), area);
}

fn empty_state(frame: &mut Frame, area: Rect, snap: &Snapshot) {
    let mut lines = vec![
        Line::from(""),
        Line::styled("No agents found.", theme::bold()),
        Line::from(""),
        Line::from("Start Claude Code or Copilot CLI in a herdr pane;"),
        Line::from("it will appear here automatically."),
    ];
    if snap.source == "standalone" {
        lines.push(Line::from(""));
        lines.push(Line::styled(
            "(standalone: showing sessions active in the last hour)",
            theme::dim(),
        ));
    }
    frame.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true })
            .block(Block::bordered()),
        area,
    );
}

fn main_panel(frame: &mut Frame, area: Rect, r: &RootSnapshot, now: DateTime<Utc>) {
    let mut title = format!(" {} ", r.label);
    let meta: Vec<String> = [
        r.harness.map(|h| h.label().to_string()),
        r.tree.as_ref().and_then(|t| t.node.model.clone()),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !meta.is_empty() {
        title.push_str(&format!("({}) ", meta.join(" · ")));
    }
    let block = Block::bordered()
        .title(Span::styled(
            format::fit(&title, area.width.saturating_sub(4) as usize),
            theme::bold(),
        ))
        .border_style(theme::status_style(r.status));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let w = inner.width as usize;

    let mut lines: Vec<Line> = Vec::new();
    let Some(tree) = &r.tree else {
        lines.push(status_line(r.status, None, w));
        lines.push(Line::from(""));
        lines.push(Line::styled(
            match r.harness {
                Some(_) => {
                    "Session log not found yet. Installing herdr's integration \
                            (`herdr integration install claude|copilot`) gives an exact match."
                }
                None => "Not a supported harness: only herdr's status is shown.",
            },
            theme::dim(),
        ));
        frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
        return;
    };
    let n = &tree.node;

    let mut stats = format!("tools {}", n.stats.tool_calls);
    if n.stats.tool_errors > 0 {
        stats.push_str(&format!(" ({} failed)", n.stats.tool_errors));
    }
    let tok = n.stats.input_tokens + n.stats.output_tokens;
    if tok > 0 {
        stats.push_str(&format!("  tokens {}", format::tokens(tok)));
    }
    let subs = count_subagents(tree);
    if subs.0 > 0 {
        stats.push_str(&format!("  subagents {} ({} running)", subs.0, subs.1));
    }
    let updated = format::since(n.updated_at, now).map(|s| format!("updated {s} ago"));
    lines.push(status_line(r.status, updated, w));
    lines.push(Line::styled(format::fit(&stats, w), theme::dim()));

    if r.matched_by == Some(MatchKind::Cwd) {
        lines.push(Line::styled(
            format::fit("log matched by working directory (best guess)", w),
            Style::default().fg(Color::Yellow),
        ));
    }
    lines.push(Line::from(""));

    match (&n.current, &n.last_message) {
        (Some(c), _) => lines.push(labelled("Now  ", &c.label, c.detail.as_deref(), w)),
        (None, Some(m)) => lines.push(labelled("Said ", "", Some(m), w)),
        _ => {}
    }

    let room = (inner.height as usize).saturating_sub(lines.len() + 2);
    if room > 0 && !n.recent.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::styled("Recent", theme::bold()));
        for a in n.recent.iter().rev().take(room) {
            lines.push(activity_line(a, w));
        }
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

fn count_subagents(t: &crate::session::TreeNode) -> (usize, usize) {
    let mut total = 0;
    let mut running = 0;
    let mut stack: Vec<_> = t.children.iter().collect();
    while let Some(c) = stack.pop() {
        total += 1;
        if matches!(c.status, Some(Status::Working | Status::Blocked)) {
            running += 1;
        }
        stack.extend(c.children.iter());
    }
    (total, running)
}

fn status_line(s: Status, extra: Option<String>, w: usize) -> Line<'static> {
    let mut spans = vec![Span::styled(
        format!("{} {}", theme::glyph(s), theme::word(s)),
        theme::status_style(s),
    )];
    if let Some(e) = extra {
        spans.push(Span::styled(format!("  {e}"), theme::dim()));
    }
    fit_spans(spans, w)
}

fn labelled(label: &str, tool: &str, detail: Option<&str>, w: usize) -> Line<'static> {
    let mut spans = vec![Span::styled(label.to_string(), theme::bold())];
    if !tool.is_empty() {
        spans.push(Span::styled(
            format!("{tool} "),
            Style::default().fg(Color::Cyan),
        ));
    }
    if let Some(d) = detail {
        spans.push(Span::raw(d.to_string()));
    }
    fit_spans(spans, w)
}

fn activity_line(a: &crate::session::Activity, w: usize) -> Line<'static> {
    let time =
        a.at.map(|t| t.with_timezone(&Local).format("%H:%M:%S ").to_string())
            .unwrap_or_else(|| "         ".into());
    let (label, style) = match (a.kind, a.ok) {
        (ActivityKind::Spawn, _) => (
            format!("↳ {}", a.label),
            Style::default().fg(Color::Magenta),
        ),
        (ActivityKind::Message, _) => ("msg".to_string(), theme::dim()),
        (ActivityKind::Tool, Some(false)) => (a.label.clone(), Style::default().fg(Color::Red)),
        (ActivityKind::Tool, None) => (a.label.clone(), Style::default().fg(Color::Cyan)),
        (ActivityKind::Tool, Some(true)) => (a.label.clone(), Style::default()),
    };
    let spans = vec![
        Span::styled(time, theme::dim()),
        Span::styled(format!("{label:<6} "), style),
        Span::raw(a.detail.clone().unwrap_or_default()),
    ];
    fit_spans(spans, w)
}

/// Lines a card takes (plus one separator between cards).
pub const CARD_HEIGHT: usize = 3;

fn subagent_panel(
    frame: &mut Frame,
    area: Rect,
    rows: &[Row],
    hidden: usize,
    app: &App,
    now: DateTime<Utc>,
    side_by_side: bool,
) {
    let mut title = format!(" Subagents {} ", rows.len());
    if hidden > 0 {
        title.push_str(&format!("({hidden} done hidden) "));
    }
    let block = Block::bordered().title(Span::styled(title, theme::bold()));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 || inner.width == 0 {
        return;
    }
    let w = inner.width as usize;
    let h = inner.height as usize;

    if rows.is_empty() {
        let msg = if hidden > 0 {
            "All subagents are done (h to show)"
        } else {
            "No subagents yet"
        };
        frame.render_widget(Paragraph::new(Line::styled(msg, theme::dim())), inner);
        return;
    }

    let selected = rows
        .iter()
        .position(|r| Some(&r.node.key) == app.selected.as_ref());
    // Cards when every row fits as a card (side-by-side layout only).
    let cards = side_by_side && rows.len() * (CARD_HEIGHT + 1) <= h + 1;
    let per = if cards { CARD_HEIGHT + 1 } else { 1 };
    let fit_n = (h / per).max(1);
    let first = match selected {
        Some(s) if s >= fit_n => s + 1 - fit_n,
        _ => 0,
    };

    let mut lines: Vec<Line> = Vec::new();
    for (i, row) in rows.iter().enumerate().skip(first).take(fit_n) {
        let sel = Some(i) == selected;
        if cards {
            if i > first {
                lines.push(Line::styled("─".repeat(w), theme::dim()));
            }
            lines.extend(card(row, sel, now, w));
        } else {
            lines.push(compact_row(row, sel, now, w));
        }
    }
    frame.render_widget(Paragraph::new(lines), inner);

    // Scroll hint when rows are cut off.
    if rows.len() > fit_n {
        let label = format!(
            " {}-{}/{} ",
            first + 1,
            (first + fit_n).min(rows.len()),
            rows.len()
        );
        let x = area.right().saturating_sub(label.len() as u16 + 1);
        if x > area.x {
            frame.render_widget(
                Paragraph::new(Span::styled(label.clone(), theme::dim())),
                Rect::new(x, area.bottom() - 1, label.len() as u16, 1),
            );
        }
    }
}

fn elapsed(node: &Node, status: Status, now: DateTime<Utc>) -> Option<String> {
    if let Some(ms) = node.stats.duration_ms {
        return Some(format::duration((ms / 1000) as i64));
    }
    if matches!(status, Status::Working | Status::Blocked) {
        format::since(node.started_at, now)
    } else {
        format::between(node.started_at, node.finished_at.or(node.updated_at))
    }
}

fn name(node: &Node) -> String {
    node.agent_type.clone().unwrap_or_else(|| "subagent".into())
}

fn card(row: &Row, sel: bool, now: DateTime<Utc>, w: usize) -> Vec<Line<'static>> {
    let n = row.node;
    let indent = "  ".repeat(row.depth.min(4));
    let marker = if sel { "▸" } else { " " };
    let mut head = vec![
        Span::styled(format!("{marker}{indent}"), theme::bold()),
        Span::styled(
            format!("{} ", theme::glyph(row.status)),
            theme::status_style(row.status),
        ),
        Span::styled(name(n), theme::bold()),
    ];
    let mut tail = String::new();
    if let Some(e) = elapsed(n, row.status, now) {
        tail.push_str(&format!("  {e}"));
    }
    if row.status != Status::Working {
        tail.push_str(&format!("  {}", theme::word(row.status)));
    }
    if n.background {
        tail.push_str("  bg");
    }
    head.push(Span::styled(tail, theme::dim()));

    let pad = format!(" {indent}  ");
    let desc = n
        .description
        .as_deref()
        .map(|d| format!("{pad}\"{d}\""))
        .unwrap_or_else(|| pad.clone());
    let detail = if let Some(e) = &n.error {
        Line::styled(
            format::fit(&format!("{pad}{e}"), w),
            Style::default().fg(Color::Red),
        )
    } else if let Some(c) = &n.current {
        fit_spans(
            vec![
                Span::raw(pad.clone()),
                Span::styled(format!("{} ", c.label), Style::default().fg(Color::Cyan)),
                Span::raw(c.detail.clone().unwrap_or_default()),
            ],
            w,
        )
    } else {
        let mut s = format!("{pad}tools {}", n.stats.tool_calls);
        if let Some(t) = n.stats.total_tokens {
            s.push_str(&format!(" · tokens {}", format::tokens(t)));
        }
        if let Some(m) = &n.model {
            s.push_str(&format!(" · {m}"));
        }
        Line::styled(format::fit(&s, w), theme::dim())
    };
    let style = if sel {
        theme::selected()
    } else {
        Style::default()
    };
    vec![
        fit_spans(head, w).style(style),
        Line::from(format::fit(&desc, w)),
        detail,
    ]
}

fn compact_row(row: &Row, sel: bool, now: DateTime<Utc>, w: usize) -> Line<'static> {
    let n = row.node;
    let indent = "  ".repeat(row.depth.min(4));
    let marker = if sel { "▸" } else { " " };
    let mut spans = vec![
        Span::raw(format!("{marker}{indent}")),
        Span::styled(
            format!("{} ", theme::glyph(row.status)),
            theme::status_style(row.status),
        ),
        Span::styled(format!("{} ", name(n)), theme::bold()),
    ];
    let mut tail = String::new();
    if let Some(e) = elapsed(n, row.status, now) {
        tail.push_str(&format!("{e} "));
    }
    if row.status != Status::Working {
        tail.push_str(&format!("{} ", theme::word(row.status)));
    }
    spans.push(Span::styled(tail, theme::dim()));
    let what = n
        .current
        .as_ref()
        .map(|c| format!("{} {}", c.label, c.detail.as_deref().unwrap_or("")))
        .or_else(|| n.description.as_ref().map(|d| format!("\"{d}\"")))
        .unwrap_or_default();
    spans.push(Span::raw(what));
    let line = fit_spans(spans, w);
    if sel {
        line.style(theme::selected())
    } else {
        line
    }
}

/// Truncate a run of spans to `width` columns, adding `…` if cut.
fn fit_spans(spans: Vec<Span<'static>>, width: usize) -> Line<'static> {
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
        t.draw(|f| render(f, snap, app, Utc::now())).unwrap();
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
