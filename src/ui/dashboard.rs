//! The dashboard: main agent panel plus the subagent list.

use super::layout::{GRID_CARD_WIDTH, ListMode};
use super::{RenderCtx, fit_spans, format, theme};
use crate::app::{App, Focus, Row};
use crate::monitor::{MatchKind, RootSnapshot, Snapshot};
use crate::session::{Activity, ActivityKind, Node, Status, TreeNode};
use chrono::{DateTime, Utc};
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Paragraph, Wrap},
};

/// Lines a card takes (plus one separator between cards).
pub const CARD_HEIGHT: usize = 3;

/// A bordered panel; the focused one gets a thick border.
pub(crate) fn panel(title: Span<'static>, focused: bool) -> Block<'static> {
    let b = Block::bordered().title(title);
    if focused {
        b.border_type(BorderType::Thick)
    } else {
        b
    }
}

pub fn empty_state(frame: &mut Frame, area: Rect, snap: &Snapshot) {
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

pub fn main_panel(
    frame: &mut Frame,
    area: Rect,
    r: &RootSnapshot,
    app: &App,
    ctx: &RenderCtx,
    compact: bool,
) {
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
    let focused = app.focus == Focus::Main && app.detail.is_none();
    let block = panel(
        Span::styled(
            format::fit(&title, area.width.saturating_sub(4) as usize),
            theme::bold(),
        ),
        focused,
    )
    .border_style(theme::status_style(r.status));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let w = inner.width as usize;

    let Some(tree) = &r.tree else {
        let mut lines = vec![status_line(r.status, None, w)];
        if !compact {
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
        }
        frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
        return;
    };
    let n = &tree.node;

    if compact {
        // One line: status · what it's doing · counts.
        let mut spans = vec![Span::styled(
            format!("{} {} ", theme::glyph(r.status), theme::word(r.status)),
            theme::status_style(r.status),
        )];
        let subs = count_subagents(tree);
        let mut counts = format!(" tools {}", n.stats.tool_calls);
        if subs.0 > 0 {
            counts.push_str(&format!(" · subagents {}/{}", subs.1, subs.0));
        }
        match (&n.current, &n.last_message) {
            (Some(c), _) => {
                spans.push(Span::styled(
                    format!("{} ", c.label),
                    Style::default().fg(Color::Cyan),
                ));
                spans.push(Span::raw(c.detail.clone().unwrap_or_default()));
            }
            (None, Some(m)) => spans.push(Span::raw(m.clone())),
            _ => {}
        }
        // Counts go on the right when there's room, otherwise they're dropped.
        let line = fit_spans(spans, w.saturating_sub(counts.len() + 1));
        let pad = w.saturating_sub(line.width() + counts.chars().count());
        let mut spans = line.spans;
        spans.push(Span::raw(" ".repeat(pad)));
        spans.push(Span::styled(counts, theme::dim()));
        frame.render_widget(Paragraph::new(fit_spans(spans, w)), inner);
        return;
    }

    let mut lines: Vec<Line> = Vec::new();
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
    let updated = format::since(n.updated_at, ctx.now).map(|s| format!("updated {s} ago"));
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
            lines.push(activity_line(a, ctx, w));
        }
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

pub(crate) fn count_subagents(t: &TreeNode) -> (usize, usize) {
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

pub(crate) fn status_line(s: Status, extra: Option<String>, w: usize) -> Line<'static> {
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

/// One timeline entry: `12:01:02 ✓ Read  src/main.rs`.
pub(crate) fn activity_line(a: &Activity, ctx: &RenderCtx, w: usize) -> Line<'static> {
    let time =
        a.at.map(|t| format!("{} ", ctx.clock(t)))
            .unwrap_or_else(|| "         ".into());
    let (mark, label, style) = match (a.kind, a.ok) {
        (ActivityKind::Spawn, _) => (
            " ",
            format!("↳ {}", a.label),
            Style::default().fg(Color::Magenta),
        ),
        (ActivityKind::Message, _) => (" ", "msg".to_string(), theme::dim()),
        (ActivityKind::Tool, Some(false)) => {
            ("✗", a.label.clone(), Style::default().fg(Color::Red))
        }
        (ActivityKind::Tool, None) => ("…", a.label.clone(), Style::default().fg(Color::Cyan)),
        (ActivityKind::Tool, Some(true)) => ("✓", a.label.clone(), Style::default()),
    };
    let spans = vec![
        Span::styled(time, theme::dim()),
        Span::styled(format!("{mark} "), style),
        Span::styled(format!("{label:<6} "), style),
        Span::raw(a.detail.clone().unwrap_or_default()),
    ];
    fit_spans(spans, w)
}

pub fn subagent_panel(
    frame: &mut Frame,
    area: Rect,
    rows: &[Row],
    hidden: usize,
    app: &App,
    ctx: &RenderCtx,
    mode: ListMode,
) {
    let mut title = format!(" Subagents {} ", rows.len());
    if hidden > 0 {
        title.push_str(&format!("({hidden} done hidden) "));
    }
    if app.follow {
        title.push_str("· following ");
    }
    let focused = app.focus == Focus::Subagents;
    let block = panel(Span::styled(title, theme::bold()), focused);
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

    // Cards and grids only when every card fits; otherwise one line each.
    let per = CARD_HEIGHT + 1;
    let cols = match mode {
        ListMode::Grid => (inner.width / GRID_CARD_WIDTH).max(1) as usize,
        _ => 1,
    };
    let cards_fit = rows.len().div_ceil(cols) * per <= h + 1;
    if mode != ListMode::Rows && cards_fit {
        let cw = inner.width / cols as u16;
        for (i, row) in rows.iter().enumerate() {
            let (col, line) = ((i % cols) as u16, (i / cols) as u16);
            let rect = Rect::new(
                inner.x + col * cw,
                inner.y + line * per as u16,
                // A one-column gap between grid columns.
                if cols > 1 { cw - 1 } else { cw },
                CARD_HEIGHT as u16,
            );
            let lines = card(row, Some(i) == selected, ctx.now, rect.width as usize);
            frame.render_widget(Paragraph::new(lines), rect);
            if cols == 1 && i + 1 < rows.len() {
                let sep = Rect::new(inner.x, rect.bottom(), inner.width, 1);
                frame.render_widget(
                    Paragraph::new(Line::styled("─".repeat(w), theme::dim())),
                    sep,
                );
            }
        }
        return;
    }

    let fit_n = h.max(1);
    let first = match selected {
        Some(s) if s >= fit_n => s + 1 - fit_n,
        _ => 0,
    };
    let lines: Vec<Line> = rows
        .iter()
        .enumerate()
        .skip(first)
        .take(fit_n)
        .map(|(i, row)| compact_row(row, Some(i) == selected, ctx.now, w))
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);

    // Scroll hint when rows are cut off.
    if rows.len() > fit_n {
        let label = format!(
            " {}-{}/{} ",
            first + 1,
            (first + fit_n).min(rows.len()),
            rows.len()
        );
        let lw = label.chars().count() as u16;
        let x = area.right().saturating_sub(lw + 1);
        if x > area.x {
            frame.render_widget(
                Paragraph::new(Span::styled(label, theme::dim())),
                Rect::new(x, area.bottom() - 1, lw, 1),
            );
        }
    }
}

pub(crate) fn elapsed(node: &Node, status: Status, now: DateTime<Utc>) -> Option<String> {
    if let Some(ms) = node.stats.duration_ms {
        return Some(format::duration((ms / 1000) as i64));
    }
    if matches!(status, Status::Working | Status::Blocked) {
        format::since(node.started_at, now)
    } else {
        format::between(node.started_at, node.finished_at.or(node.updated_at))
    }
}

pub(crate) fn name(node: &Node) -> String {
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
