//! The agents view: every root agent, grouped by herdr workspace, to pick
//! the main agent from.

use super::dashboard::{count_subagents, panel};
use super::{RenderCtx, fit_spans, format, theme};
use crate::app::App;
use crate::monitor::{RootSnapshot, Snapshot};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

pub fn render(frame: &mut Frame, area: Rect, snap: &Snapshot, app: &App, ctx: &RenderCtx) {
    let title = format!(" Agents {} ", snap.roots.len());
    let block = panel(Span::styled(title, theme::bold()), true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let w = inner.width as usize;
    if snap.roots.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::styled("No agents found.", theme::dim())),
            inner,
        );
        return;
    }
    let cursor = app.agents.unwrap_or(0);

    // Two lines per agent, plus a heading whenever the workspace changes.
    let mut lines: Vec<Line> = Vec::new();
    let mut cursor_line = 0;
    let mut last_ws: Option<&str> = None;
    for (i, r) in snap.roots.iter().enumerate() {
        let ws = r.herdr.as_ref().map(|h| h.workspace_id.as_str());
        if ws != last_ws && ws.is_some() {
            if !lines.is_empty() {
                lines.push(Line::from(""));
            }
            lines.push(Line::styled(
                format!("workspace {}", ws.unwrap_or("")),
                theme::dim(),
            ));
            last_ws = ws;
        }
        if i == cursor {
            cursor_line = lines.len();
        }
        lines.extend(entry(
            r,
            i == cursor,
            app.main.as_ref() == Some(&r.id),
            ctx,
            w,
        ));
    }

    // Keep the cursor's entry on screen.
    let h = inner.height as usize;
    let first = (cursor_line + 2).saturating_sub(h);
    let lines: Vec<Line> = lines.into_iter().skip(first).take(h).collect();
    frame.render_widget(Paragraph::new(lines), inner);
}

fn entry(
    r: &RootSnapshot,
    cursor: bool,
    is_main: bool,
    ctx: &RenderCtx,
    w: usize,
) -> [Line<'static>; 2] {
    let marker = if cursor { "▸" } else { " " };
    let mut head = vec![
        Span::raw(format!("{marker} ")),
        Span::styled(
            format!("{} ", theme::glyph(r.status)),
            theme::status_style(r.status),
        ),
        Span::styled(r.label.clone(), theme::bold()),
    ];
    let mut tail = Vec::new();
    if let Some(h) = &r.herdr {
        tail.push(h.pane_id.clone());
    }
    if let Some(h) = r.harness {
        tail.push(h.label().to_string());
    }
    tail.push(theme::word(r.status).to_string());
    if is_main {
        tail.push("main".into());
    }
    head.push(Span::styled(
        format!("  {}", tail.join(" · ")),
        theme::dim(),
    ));

    let mut second = vec![Span::raw("    ")];
    match &r.tree {
        Some(t) => {
            let (subs, running) = count_subagents(t);
            if subs > 0 {
                second.push(Span::styled(
                    format!("subagents {subs} ({running} running)  "),
                    theme::dim(),
                ));
            }
            if let Some(c) = &t.node.current {
                second.push(Span::styled(
                    format!("{} ", c.label),
                    Style::default().fg(Color::Cyan),
                ));
                second.push(Span::raw(c.detail.clone().unwrap_or_default()));
            } else if let Some(s) = format::since(t.node.updated_at, ctx.now) {
                second.push(Span::styled(format!("updated {s} ago"), theme::dim()));
            }
        }
        None => second.push(Span::styled("no session log found", theme::dim())),
    }
    let head = fit_spans(head, w);
    [
        if cursor {
            head.style(theme::selected())
        } else {
            head
        },
        fit_spans(second, w),
    ]
}
