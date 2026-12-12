//! Detail view for one agent: header, prompt, result or error, and a
//! scrollable timeline that follows new activity until you scroll up.

use super::dashboard::{elapsed, name, panel};
use super::{RenderCtx, fit_spans, format, theme};
use crate::app::{Detail, find};
use crate::harness::Harness;
use crate::monitor::RootSnapshot;
use crate::session::{Status, TreeNode};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use std::path::PathBuf;

pub fn render(
    frame: &mut Frame,
    area: Rect,
    root: &RootSnapshot,
    t: &TreeNode,
    d: &Detail,
    ctx: &RenderCtx,
) {
    let n = &t.node;
    let is_root = d.target.is_none();
    let status = if is_root {
        root.status
    } else {
        t.status.unwrap_or(Status::Unknown)
    };
    let title = if is_root {
        format!(" {} ", root.label)
    } else {
        match &n.description {
            Some(desc) => format!(" {} — {} ", name(n), desc),
            None => format!(" {} ", name(n)),
        }
    };
    let right = format!(" {} {} ", theme::glyph(status), theme::word(status));
    let room = (area.width as usize).saturating_sub(right.chars().count() + 4);
    let block = panel(Span::styled(format::fit(&title, room), theme::bold()), true)
        .title_top(Line::styled(right, theme::status_style(status)).right_aligned())
        .border_style(theme::status_style(status));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let w = inner.width as usize;
    let h = inner.height as usize;
    let mut top: Vec<Line> = Vec::new();

    // Who, what, how much.
    let mut meta = Vec::new();
    if !is_root {
        let parent = n
            .parent
            .as_deref()
            .and_then(|k| root.tree.as_ref().and_then(|tr| find(tr, k)))
            .map(|p| {
                if p.node.parent.is_none() {
                    "main".to_string()
                } else {
                    name(&p.node)
                }
            })
            .unwrap_or_else(|| "main".into());
        meta.push(format!("from {parent}"));
    }
    if let Some(m) = &n.model {
        meta.push(m.clone());
    }
    let mut tools = format!("tools {}", n.stats.tool_calls);
    if n.stats.tool_errors > 0 {
        tools.push_str(&format!(" ({} failed)", n.stats.tool_errors));
    }
    meta.push(tools);
    let tok = n
        .stats
        .total_tokens
        .unwrap_or(n.stats.input_tokens + n.stats.output_tokens);
    if tok > 0 {
        meta.push(format!("tokens {}", format::tokens(tok)));
    }
    if let Some(e) = elapsed(n, status, ctx.now) {
        meta.push(e);
    }
    if n.background {
        meta.push("background".into());
    }
    top.push(Line::styled(
        format::fit(&meta.join(" · "), w),
        theme::dim(),
    ));
    if let Some(p) = log_path(root, t, is_root) {
        top.push(Line::styled(
            format!(
                "log {}",
                format::path(&p.to_string_lossy(), w.saturating_sub(4))
            ),
            theme::dim(),
        ));
    }

    // Prompt and result/error: one line collapsed, up to a third of the
    // height each when expanded.
    let section_max = (h / 3).max(1);
    if let Some(p) = &n.prompt {
        section(
            &mut top,
            "Prompt",
            "p",
            p,
            d.show_prompt,
            section_max,
            w,
            None,
        );
    }
    if let Some(e) = &n.error {
        let red = Style::default().fg(Color::Red);
        section(
            &mut top,
            "Error",
            "r",
            e,
            d.show_result,
            section_max,
            w,
            Some(red),
        );
    } else if let Some(r) = &n.result {
        section(
            &mut top,
            "Result",
            "r",
            r,
            d.show_result,
            section_max,
            w,
            None,
        );
    }

    // Timeline gets whatever is left (at least a couple of lines).
    let mut timeline: Vec<Line> = Vec::new();
    for a in &n.recent {
        timeline.push(super::dashboard::activity_line(a, ctx, w));
        if let Some(e) = &a.error {
            timeline.push(Line::styled(
                format::fit(&format!("           {e}"), w),
                Style::default().fg(Color::Red),
            ));
        }
    }
    let keep = h.saturating_sub(2).min(top.len());
    top.truncate(keep);
    let page = h.saturating_sub(top.len() + 1);
    let total = timeline.len();
    let max_scroll = total.saturating_sub(page);
    d.max_scroll.set(max_scroll);
    d.page.set(page);
    let from_bottom = d.from_bottom.min(max_scroll);
    let start = total - page.min(total) - from_bottom;

    let label = Span::styled("Timeline", theme::bold());
    let state = if total == 0 {
        "no activity yet".to_string()
    } else if from_bottom == 0 {
        "following".to_string()
    } else {
        format!("↓ {from_bottom} newer (G to follow)")
    };
    let pad = w.saturating_sub(8 + state.chars().count());
    top.push(fit_spans(
        vec![
            label,
            Span::raw(" ".repeat(pad)),
            Span::styled(state, theme::dim()),
        ],
        w,
    ));
    top.extend(timeline.into_iter().skip(start).take(page));
    frame.render_widget(Paragraph::new(top), inner);
}

#[allow(clippy::too_many_arguments)]
fn section(
    out: &mut Vec<Line<'static>>,
    title: &str,
    key: &str,
    text: &str,
    open: bool,
    max: usize,
    w: usize,
    style: Option<Style>,
) {
    let arrow = if open { "▾" } else { "▸" };
    let style = style.unwrap_or_default();
    if !open {
        let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
        out.push(fit_spans(
            vec![
                Span::styled(format!("{arrow} {title} "), theme::bold().patch(style)),
                Span::styled(format!("({key}) "), theme::dim()),
                Span::styled(first.trim().to_string(), style),
            ],
            w,
        ));
        return;
    }
    out.push(fit_spans(
        vec![
            Span::styled(format!("{arrow} {title} "), theme::bold().patch(style)),
            Span::styled(format!("({key})"), theme::dim()),
        ],
        w,
    ));
    let lines = format::wrap(text.trim_end(), w.saturating_sub(2));
    let cut = lines.len() > max;
    let take = if cut { max.saturating_sub(1) } else { max };
    for l in lines.iter().take(take) {
        out.push(Line::styled(format!("  {l}"), style));
    }
    if cut {
        out.push(Line::styled(
            format!("  … {} more lines", lines.len() - take),
            theme::dim(),
        ));
    }
}

/// Where this agent's activity is logged, for opening it by hand.
fn log_path(root: &RootSnapshot, t: &TreeNode, is_root: bool) -> Option<PathBuf> {
    let session = root.session_path.as_ref()?;
    match (root.harness, is_root, &t.node.agent_id) {
        (Some(Harness::ClaudeCode), false, Some(id)) => Some(
            session
                .with_extension("")
                .join("subagents")
                .join(format!("agent-{id}.jsonl")),
        ),
        _ => Some(session.clone()),
    }
}
