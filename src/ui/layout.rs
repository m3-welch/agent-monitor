//! Size breakpoints: a pure function from terminal area to panel rects.
//! M2 has the wide and narrow arrangements; M3 adds medium/short tiers and
//! hysteresis (see docs/plan/04-tui-design.md).

use ratatui::layout::Rect;

pub const MIN_WIDTH: u16 = 40;
pub const MIN_HEIGHT: u16 = 8;
/// At or above this width, main and subagents sit side by side.
pub const WIDE_WIDTH: u16 = 120;
pub const WIDE_MIN_HEIGHT: u16 = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    TooSmall,
    Panels {
        header: Rect,
        main: Rect,
        subagents: Rect,
        footer: Rect,
        side_by_side: bool,
    },
}

pub fn plan(area: Rect, subagent_rows: usize) -> Plan {
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        return Plan::TooSmall;
    }
    let header = Rect::new(area.x, area.y, area.width, 1);
    let footer = Rect::new(area.x, area.bottom() - 1, area.width, 1);
    let body = Rect::new(area.x, area.y + 1, area.width, area.height - 2);

    if area.width >= WIDE_WIDTH && area.height >= WIDE_MIN_HEIGHT {
        // Side panel ~38% of the width, 34–64 columns; main keeps ≥55%.
        let side = (area.width as u32 * 38 / 100).clamp(34, 64) as u16;
        let side = side.min(area.width - area.width * 55 / 100);
        let main_w = body.width - side;
        return Plan::Panels {
            header,
            main: Rect::new(body.x, body.y, main_w, body.height),
            subagents: Rect::new(body.x + main_w, body.y, side, body.height),
            footer,
            side_by_side: true,
        };
    }

    // Stacked: the list takes what its rows need, up to 45% of the body,
    // and the main panel keeps the rest (always the bigger share).
    let want = subagent_rows.max(1) as u16 + 2;
    let cap = (body.height * 45 / 100).max(3);
    let list_h = want.clamp(3, cap).min(body.height.saturating_sub(4));
    let main_h = body.height - list_h;
    Plan::Panels {
        header,
        main: Rect::new(body.x, body.y, body.width, main_h),
        subagents: Rect::new(body.x, body.y + main_h, body.width, list_h),
        footer,
        side_by_side: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panels(w: u16, h: u16, rows: usize) -> (Rect, Rect, bool) {
        match plan(Rect::new(0, 0, w, h), rows) {
            Plan::Panels {
                main,
                subagents,
                side_by_side,
                ..
            } => (main, subagents, side_by_side),
            Plan::TooSmall => panic!("too small at {w}x{h}"),
        }
    }

    #[test]
    fn too_small_boundaries() {
        assert_eq!(plan(Rect::new(0, 0, 39, 30), 0), Plan::TooSmall);
        assert_eq!(plan(Rect::new(0, 0, 100, 7), 0), Plan::TooSmall);
        assert_ne!(plan(Rect::new(0, 0, 40, 8), 0), Plan::TooSmall);
    }

    #[test]
    fn wide_is_side_by_side_with_bigger_main() {
        for w in [120, 140, 200, 300] {
            let (main, sub, side) = panels(w, 30, 3);
            assert!(side);
            assert!(
                main.width > sub.width,
                "{w}: main {} sub {}",
                main.width,
                sub.width
            );
            assert_eq!(main.width + sub.width, w);
            assert!(sub.width >= 34 && sub.width <= 64);
        }
    }

    #[test]
    fn narrow_stacks_and_main_stays_bigger() {
        for (w, h, rows) in [(119, 40, 50), (80, 24, 3), (40, 8, 10), (60, 12, 0)] {
            let (main, sub, side) = panels(w, h, rows);
            assert!(!side);
            assert_eq!(main.width, w);
            assert!(main.height > sub.height, "{w}x{h}: {main:?} {sub:?}");
            assert_eq!(main.height + sub.height, h - 2);
            assert!(sub.height >= 3 || h < 12);
        }
    }

    #[test]
    fn list_height_follows_row_count() {
        let (_, few, _) = panels(80, 40, 2);
        let (_, many, _) = panels(80, 40, 30);
        assert_eq!(few.height, 4);
        assert!(many.height > few.height);
    }

    #[test]
    fn wide_needs_some_height() {
        let (_, _, side) = panels(150, 11, 2);
        assert!(!side);
    }
}
