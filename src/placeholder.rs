//! M0 placeholder screen. Replaced by the real dashboard in M2.

use crate::context::HerdrContext;
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Paragraph, Wrap},
};

/// Below this size we show a single "too small" message (see 04-tui-design).
pub const MIN_WIDTH: u16 = 40;
pub const MIN_HEIGHT: u16 = 8;

pub fn render(frame: &mut Frame, ctx: &HerdrContext) {
    let area = frame.area();
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        render_too_small(frame, area);
        return;
    }

    let block = Block::bordered().title(" Agent Monitor ");
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let [body, footer] = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(inner);

    let label = Style::default().add_modifier(Modifier::BOLD);
    let opt = |v: &Option<String>| v.clone().unwrap_or_else(|| "-".into());
    let lines = vec![
        Line::from("M0 scaffold: the dashboard is not implemented yet."),
        Line::from(""),
        Line::from(vec![
            Span::styled("size      ", label),
            Span::raw(format!("{}x{}", area.width, area.height)),
        ]),
        Line::from(vec![
            Span::styled("herdr     ", label),
            Span::raw(if ctx.in_herdr {
                "yes"
            } else {
                "no (standalone)"
            }),
        ]),
        Line::from(vec![
            Span::styled("plugin    ", label),
            Span::raw(opt(&ctx.plugin_id)),
        ]),
        Line::from(vec![
            Span::styled("pane      ", label),
            Span::raw(opt(&ctx.pane_id)),
        ]),
        Line::from(vec![
            Span::styled("workspace ", label),
            Span::raw(opt(&ctx.workspace_id)),
        ]),
        Line::from(vec![
            Span::styled("socket    ", label),
            Span::raw(opt(&ctx.socket_path)),
        ]),
    ];
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), body);
    frame.render_widget(Paragraph::new("q quit"), footer);
}

fn render_too_small(frame: &mut Frame, area: Rect) {
    let msg = format!(
        "Agent Monitor needs ≥{MIN_WIDTH}x{MIN_HEIGHT} (now {}x{})",
        area.width, area.height
    );
    let [mid] = Layout::vertical([Constraint::Length(1)])
        .flex(ratatui::layout::Flex::Center)
        .areas(area);
    frame.render_widget(
        Paragraph::new(msg)
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true }),
        mid,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    fn draw(w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| render(f, &HerdrContext::default())).unwrap();
        let buf = t.backend().buffer().clone();
        buf.content.iter().map(|c| c.symbol()).collect()
    }

    #[test]
    fn renders_at_many_sizes_without_panicking() {
        for (w, h) in [(1, 1), (20, 5), (39, 8), (40, 8), (80, 24), (200, 60)] {
            draw(w, h);
        }
    }

    #[test]
    fn shows_too_small_message_below_minimum() {
        assert!(draw(39, 10).contains("needs"));
        assert!(draw(60, 7).contains("needs"));
        assert!(!draw(40, 8).contains("needs"));
    }

    #[test]
    fn shows_current_size() {
        assert!(draw(80, 24).contains("80x24"));
    }
}
