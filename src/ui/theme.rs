//! Status glyphs and colours. Uses the 16-colour palette so herdr/terminal
//! themes apply; status is always shown by glyph and word, never colour alone.

use crate::session::Status;
use ratatui::style::{Color, Modifier, Style};

pub fn glyph(s: Status) -> &'static str {
    match s {
        Status::Working => "●",
        Status::Blocked => "◐",
        Status::Idle => "○",
        Status::Done => "✓",
        Status::Failed => "✗",
        Status::Cancelled => "⊘",
        Status::Unknown => "?",
    }
}

pub fn word(s: Status) -> &'static str {
    match s {
        Status::Working => "working",
        Status::Blocked => "blocked",
        Status::Idle => "idle",
        Status::Done => "done",
        Status::Failed => "failed",
        Status::Cancelled => "cancelled",
        Status::Unknown => "unknown",
    }
}

pub fn color(s: Status) -> Color {
    match s {
        Status::Working => Color::Cyan,
        Status::Blocked => Color::Yellow,
        Status::Idle => Color::Gray,
        Status::Done => Color::Green,
        Status::Failed => Color::Red,
        Status::Cancelled => Color::DarkGray,
        Status::Unknown => Color::DarkGray,
    }
}

pub fn status_style(s: Status) -> Style {
    Style::default().fg(color(s))
}

pub fn dim() -> Style {
    Style::default().fg(Color::DarkGray)
}

pub fn bold() -> Style {
    Style::default().add_modifier(Modifier::BOLD)
}

pub fn selected() -> Style {
    Style::default().add_modifier(Modifier::REVERSED)
}
