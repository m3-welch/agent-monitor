//! Size tiers and panel rects. Pure: area (+ previous tier) in, rects out.
//! Tiers and thresholds follow docs/plan/04-tui-design.md.

use ratatui::layout::Rect;

pub const MIN_WIDTH: u16 = 40;
pub const MIN_HEIGHT: u16 = 8;
pub const WIDE_WIDTH: u16 = 120;
pub const MEDIUM_WIDTH: u16 = 80;
/// Below this height the main panel collapses to a summary.
pub const TALL_HEIGHT: u16 = 16;
/// Extra room needed to *leave* a larger tier, so dragging a pane border
/// back and forth across a threshold doesn't flip the layout every frame.
pub const HYSTERESIS_COLS: u16 = 2;
pub const HYSTERESIS_ROWS: u16 = 1;
/// Minimum width of one card in the medium tier's card grid.
pub const GRID_CARD_WIDTH: u16 = 36;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// ≥120 cols: main left, subagent cards right.
    Wide,
    /// 80–119 cols: main on top, grid of subagent cards below.
    Medium,
    /// 40–79 cols: main on top, one line per subagent below.
    Narrow,
    /// <16 rows: one-line main summary, then the subagent list.
    Short,
    /// <40×8: a single message.
    TooSmall,
}

impl Tier {
    fn rank(self) -> u8 {
        match self {
            Tier::TooSmall => 0,
            Tier::Short => 1,
            Tier::Narrow => 2,
            Tier::Medium => 3,
            Tier::Wide => 4,
        }
    }
}

pub fn tier(width: u16, height: u16, prev: Option<Tier>) -> Tier {
    if width < MIN_WIDTH || height < MIN_HEIGHT {
        return Tier::TooSmall;
    }
    let prev = prev.map(Tier::rank).unwrap_or(0);
    let tall_min = if prev >= Tier::Narrow.rank() {
        TALL_HEIGHT - HYSTERESIS_ROWS
    } else {
        TALL_HEIGHT
    };
    if height < tall_min {
        return Tier::Short;
    }
    let wide_min = if prev >= Tier::Wide.rank() {
        WIDE_WIDTH - HYSTERESIS_COLS
    } else {
        WIDE_WIDTH
    };
    let medium_min = if prev >= Tier::Medium.rank() {
        MEDIUM_WIDTH - HYSTERESIS_COLS
    } else {
        MEDIUM_WIDTH
    };
    if width >= wide_min {
        Tier::Wide
    } else if width >= medium_min {
        Tier::Medium
    } else {
        Tier::Narrow
    }
}

/// How the subagent panel lays out its rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListMode {
    /// A column of 3-line cards (falls back to rows if they don't fit).
    Cards,
    /// Cards in a grid of columns (falls back to rows if they don't fit).
    Grid,
    /// One line per subagent.
    Rows,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Areas {
    pub header: Rect,
    pub footer: Rect,
    /// Everything between header and footer.
    pub body: Rect,
    pub main: Rect,
    pub side: Rect,
    pub list_mode: ListMode,
    /// Main panel shows a one-line summary only.
    pub main_compact: bool,
    /// Detail view replaces the subagent panel (wide) instead of the body.
    pub detail_in_side: bool,
}

/// Panel rects for a tier. `rows` is the number of visible subagents;
/// `detail` widens the side panel in the wide tier. `None` for `TooSmall`.
pub fn plan(area: Rect, tier: Tier, rows: usize, detail: bool) -> Option<Areas> {
    if tier == Tier::TooSmall || area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        return None;
    }
    let header = Rect::new(area.x, area.y, area.width, 1);
    let footer = Rect::new(area.x, area.bottom() - 1, area.width, 1);
    let body = Rect::new(area.x, area.y + 1, area.width, area.height - 2);
    let rows = rows.max(1) as u16;

    let stacked = |main_h: u16, list_mode| {
        let main_h = main_h.min(body.height);
        Areas {
            header,
            footer,
            body,
            main: Rect::new(body.x, body.y, body.width, main_h),
            side: Rect::new(body.x, body.y + main_h, body.width, body.height - main_h),
            list_mode,
            main_compact: false,
            detail_in_side: false,
        }
    };

    Some(match tier {
        Tier::Wide => {
            // Side ~38% (34–64 cols); with a detail view open ~45% (40–90).
            // The main panel always keeps at least 55%.
            let (pct, lo, hi) = if detail { (45, 40, 90) } else { (38, 34, 64) };
            let side = (body.width as u32 * pct / 100).clamp(lo, hi) as u16;
            let side = side.min(body.width - body.width * 55 / 100);
            let main_w = body.width - side;
            Areas {
                header,
                footer,
                body,
                main: Rect::new(body.x, body.y, main_w, body.height),
                side: Rect::new(body.x + main_w, body.y, side, body.height),
                list_mode: ListMode::Cards,
                main_compact: false,
                detail_in_side: true,
            }
        }
        Tier::Medium => {
            // Grid of cards, each 3 lines + 1 separator; up to 40% of the body.
            let cols = ((body.width - 2) / GRID_CARD_WIDTH).max(1);
            let grid_h = rows.div_ceil(cols) * 4 + 1;
            let cap = (body.height * 40 / 100).max(4);
            let list_h = grid_h.clamp(4, cap);
            stacked(body.height - list_h, ListMode::Grid)
        }
        Tier::Narrow => {
            let cap = (body.height * 45 / 100).max(3);
            let list_h = (rows + 2).clamp(3, cap);
            stacked(body.height - list_h, ListMode::Rows)
        }
        Tier::Short => {
            // Border + summary line; the list gets the rest (at least 3 rows).
            let main_h = 3.min(body.height.saturating_sub(3)).max(1);
            let mut a = stacked(main_h, ListMode::Rows);
            a.main_compact = true;
            a
        }
        Tier::TooSmall => unreachable!(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(w: u16, h: u16) -> Rect {
        Rect::new(0, 0, w, h)
    }

    #[test]
    fn tier_boundaries() {
        assert_eq!(tier(39, 30, None), Tier::TooSmall);
        assert_eq!(tier(100, 7, None), Tier::TooSmall);
        assert_eq!(tier(40, 8, None), Tier::Short);
        assert_eq!(tier(200, 15, None), Tier::Short);
        assert_eq!(tier(40, 16, None), Tier::Narrow);
        assert_eq!(tier(79, 30, None), Tier::Narrow);
        assert_eq!(tier(80, 30, None), Tier::Medium);
        assert_eq!(tier(119, 30, None), Tier::Medium);
        assert_eq!(tier(120, 30, None), Tier::Wide);
    }

    #[test]
    fn hysteresis_on_the_way_down_only() {
        // Shrinking from wide: stays wide until 2 columns below the line.
        assert_eq!(tier(119, 30, Some(Tier::Wide)), Tier::Wide);
        assert_eq!(tier(118, 30, Some(Tier::Wide)), Tier::Wide);
        assert_eq!(tier(117, 30, Some(Tier::Wide)), Tier::Medium);
        // Growing from medium: needs the full 120.
        assert_eq!(tier(119, 30, Some(Tier::Medium)), Tier::Medium);
        assert_eq!(tier(120, 30, Some(Tier::Medium)), Tier::Wide);
        assert_eq!(tier(78, 30, Some(Tier::Medium)), Tier::Medium);
        assert_eq!(tier(77, 30, Some(Tier::Medium)), Tier::Narrow);
        assert_eq!(tier(80, 15, Some(Tier::Medium)), Tier::Medium);
        assert_eq!(tier(80, 14, Some(Tier::Medium)), Tier::Short);
        assert_eq!(tier(80, 15, Some(Tier::Short)), Tier::Short);
        // The minimum size is a hard limit.
        assert_eq!(tier(39, 30, Some(Tier::Narrow)), Tier::TooSmall);
    }

    #[test]
    fn dragging_across_a_threshold_does_not_flicker() {
        let mut t = tier(121, 30, None);
        let mut flips = 0;
        for w in [120, 119, 120, 119, 118, 119, 120, 119] {
            let next = tier(w, 30, Some(t));
            flips += (next != t) as u32;
            t = next;
        }
        assert_eq!(flips, 0);
    }

    #[test]
    fn rects_tile_the_area_and_main_is_biggest_when_tall() {
        for (w, h) in [
            (40, 16),
            (60, 20),
            (80, 24),
            (100, 30),
            (120, 40),
            (200, 60),
        ] {
            for rows in [0, 1, 3, 12, 60] {
                for detail in [false, true] {
                    let t = tier(w, h, None);
                    let a = plan(r(w, h), t, rows, detail).unwrap();
                    assert_eq!(a.body.height, h - 2);
                    let main_area = a.main.width as u32 * a.main.height as u32;
                    let side_area = a.side.width as u32 * a.side.height as u32;
                    assert_eq!(
                        main_area + side_area,
                        a.body.width as u32 * a.body.height as u32,
                        "{w}x{h}"
                    );
                    assert!(main_area > side_area, "{w}x{h} rows={rows} {t:?}");
                }
            }
        }
    }

    #[test]
    fn short_tier_compacts_main() {
        let a = plan(r(120, 12), Tier::Short, 5, false).unwrap();
        assert!(a.main_compact);
        assert_eq!(a.main.height, 3);
        assert_eq!(a.side.height, 7);
        let tiny = plan(r(40, 8), Tier::Short, 5, false).unwrap();
        assert_eq!(tiny.main.height + tiny.side.height, 6);
        assert!(tiny.side.height >= 3);
    }

    #[test]
    fn modes_per_tier() {
        assert_eq!(
            plan(r(150, 30), Tier::Wide, 3, false).unwrap().list_mode,
            ListMode::Cards
        );
        assert_eq!(
            plan(r(100, 30), Tier::Medium, 3, false).unwrap().list_mode,
            ListMode::Grid
        );
        assert_eq!(
            plan(r(60, 30), Tier::Narrow, 3, false).unwrap().list_mode,
            ListMode::Rows
        );
    }

    #[test]
    fn detail_widens_the_wide_side_panel() {
        let closed = plan(r(160, 40), Tier::Wide, 3, false).unwrap();
        let open = plan(r(160, 40), Tier::Wide, 3, true).unwrap();
        assert!(open.side.width > closed.side.width);
        assert!(open.main.width > open.side.width);
    }
}
