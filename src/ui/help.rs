//! `?` overlay: every key, grouped by where it works.

use super::{fit_spans, theme};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
    widgets::{Block, BorderType, Clear, Paragraph},
};

const KEYS: &[(&str, &[(&str, &str)])] = &[
    (
        "Dashboard",
        &[
            ("↑↓ j k", "select subagent"),
            ("g G", "first / last"),
            ("enter", "details for the selection (main agent if focused)"),
            ("tab", "focus main panel / subagent list"),
            ("h", "hide / show finished subagents"),
            ("f", "follow: keep the newest running subagent selected"),
            ("[ ]", "previous / next main agent"),
        ],
    ),
    (
        "Detail view",
        &[
            ("↑↓ PgUp PgDn", "scroll the timeline"),
            ("g G", "oldest / newest (G follows)"),
            ("p r", "expand prompt / result"),
            ("esc", "back"),
        ],
    ),
    (
        "Anywhere",
        &[
            ("a m", "agents: pick the main agent"),
            ("o", "focus the agent's herdr pane"),
            ("?", "this help"),
            ("q", "quit"),
        ],
    ),
];

pub fn render(frame: &mut Frame, area: Rect) {
    let mut lines = Vec::new();
    for (i, (group, keys)) in KEYS.iter().enumerate() {
        if i > 0 {
            lines.push(Line::from(""));
        }
        lines.push(Line::styled(*group, theme::bold()));
        for (k, what) in *keys {
            lines.push(Line::from(vec![
                Span::styled(format!("  {k:<14}"), theme::bold()),
                Span::raw(*what),
            ]));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::styled("any key to close", theme::dim()));

    let w = (lines.iter().map(|l| l.width()).max().unwrap_or(0) as u16 + 4).min(area.width);
    let h = (lines.len() as u16 + 2).min(area.height);
    let rect = Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    );
    let block = Block::bordered()
        .border_type(BorderType::Thick)
        .title(Span::styled(" Keys ", theme::bold()));
    let inner = block.inner(rect);
    let lines: Vec<Line> = lines
        .into_iter()
        .map(|l| fit_spans(l.spans, inner.width as usize))
        .collect();
    frame.render_widget(Clear, rect);
    frame.render_widget(Paragraph::new(lines).block(block), rect);
}
