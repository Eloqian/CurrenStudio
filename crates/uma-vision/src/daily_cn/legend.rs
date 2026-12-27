//! CN daily legend race pages.
use super::race::held_tickets;
use super::{DailyPage, Point, center};
use crate::{is_green_button, is_white_button};
use crate::region::Crop;

/// Distance between two rows of tiles, and the venue line of the first row
/// while the list rests at its top. Both relative to the page height.
const ROW: f64 = 0.1309;
const FIRST: f64 = 0.4848;
/// Height of one screenful in the scrollbar's own proportions.
const PAGE: f64 = 0.4508;
/// The visible part of the list.
const VIEW: [f64; 2] = [0.367, 0.803];
const COLUMNS: [f64; 3] = [0.189, 0.5, 0.811];

/// Fully visible challengers, numbered from the top left of the whole list.
pub struct LegendGrid {
    pub tiles: Vec<(u8, Point)>,
    pub at_bottom: bool,
}

impl DailyPage<'_> {
    /// One challenger with its races, hardest first. The page names the
    /// challenger in artwork only, so its owner is whoever opened it.
    pub fn legend_races(&self) -> Option<(Point, Point)> {
        self.label([0.0, 0.0, 0.32, 0.06], "日常传奇赛事")?;
        let back = self.label([0.03, 0.82, 0.2, 0.87], "返回")?;
        self.label([0.35, 0.515, 0.49, 0.54], "主要奖励")?;
        let card = self.area([0.05, 0.49, 0.95, 0.585])?;
        Some((
            ((card.x + card.width / 2) as i32, (card.y + card.height / 2) as i32),
            center(back),
        ))
    }

    /// The dialog of one legend race: its entry button and its way out.
    pub fn legend_detail(&self) -> Option<(Point, Point)> {
        self.label([0.3, 0.03, 0.7, 0.08], "赛事详情")?;
        self.label([0.4, 0.12, 0.6, 0.15], "传奇赛事")?;
        let enter = ["参赛！", "参赛!", "参赛"]
            .iter()
            .find_map(|s| self.label([0.52, 0.9, 0.92, 0.95], s))?;
        let cancel = self.label([0.08, 0.9, 0.48, 0.95], "取消")?;
        is_green_button(self.frame, enter.rect_px).then(|| (center(enter), center(cancel)))
    }

    /// The runner list against a legend, on the runner the game highlights.
    pub fn legend_lineup(&self) -> Option<(Point, Point)> {
        self.label([0.0, 0.0, 0.32, 0.05], "选择参赛优俊少女")?;
        self.line([0.13, 0.045, 0.6, 0.075])?.contains("VS").then_some(())?;
        let confirm = self.label([0.3, 0.81, 0.7, 0.88], "确定")?;
        let back = self.label([0.03, 0.82, 0.2, 0.87], "返回")?;
        is_green_button(self.frame, confirm.rect_px).then(|| (center(confirm), center(back)))
    }

    /// The one way forward once a race has been entered, with the place of its
    /// page in the race.
    pub fn legend_advance(&self) -> Option<(u8, Point)> {
        let entries = || {
            self.label([0.03, 0.055, 0.16, 0.085], "特殊")?;
            self.label([0.03, 0.89, 0.2, 0.93], "返回")?;
            self.label([0.35, 0.89, 0.65, 0.945], "继续")
        };
        // The item dialog, with nothing picked, spends one ticket.
        let items = || {
            self.label([0.35, 0.24, 0.65, 0.28], "选择道具")?;
            self.label([0.35, 0.33, 0.65, 0.36], "请选择道具")?;
            held_tickets(&self.line([0.42, 0.65, 0.7, 0.675])?, 1)?;
            ["参赛！", "参赛!", "参赛"].iter().find_map(|s| self.label([0.52, 0.68, 0.92, 0.72], s))
        };
        // The paddock. The race itself need not be watched.
        let skip = || {
            self.label([0.05, 0.02, 0.17, 0.05], "特殊")?;
            self.label([0.53, 0.895, 0.78, 0.94], "前往赛事")?;
            self.label([0.24, 0.895, 0.47, 0.94], "查看结果")
                .filter(|b| is_white_button(self.frame, b.rect_px))
        };
        let placing = || {
            self.label([0.3, 0.6, 0.45, 0.7], "第")?;
            self.label([0.55, 0.6, 0.72, 0.7], "名")?;
            self.label([0.35, 0.8, 0.65, 0.86], "点击")
        };
        let duel = || {
            self.label([0.2, 0.9, 0.37, 0.945], "排名表")?;
            self.label([0.6, 0.9, 0.85, 0.945], "继续")
        };
        let rewards = || {
            self.label([0.3, 0.17, 0.7, 0.235], "获得奖励")?;
            self.label([0.02, 0.25, 0.2, 0.275], "参赛奖励")?;
            self.label([0.35, 0.9, 0.65, 0.945], "继续")
        };
        entries()
            .map(|b| (1, b))
            .or_else(|| items().map(|b| (2, b)))
            .or_else(|| duel().map(|b| (5, b)))
            .or_else(|| rewards().map(|b| (6, b)))
            .filter(|(_, b)| is_green_button(self.frame, b.rect_px))
            .or_else(|| skip().map(|b| (3, b)))
            .or_else(|| placing().map(|b| (4, b)))
            .map(|(page, b)| (page, center(b)))
    }

    /// Thumb of the scrollbar as top and bottom within its track, 0 to 1.
    fn legend_thumb(&self) -> Option<[f64; 2]> {
        let r = self.area([0.9695, 0.376, 0.9725, 0.7893])?;
        let crop = Crop::new(self.frame, r)?;
        let dark = |y: &u32| crop.rgb(r.width / 2, *y)[0] < 150.;
        let top = (0..r.height).find(dark)?;
        let len = (top..r.height).take_while(dark).count() as u32;
        if (top + len..r.height).any(|y| dark(&y)) {
            return None;
        }
        let h = f64::from(r.height);
        Some([f64::from(top) / h, f64::from(top + len) / h])
    }

    /// The list reopens wherever it was left. The scrollbar tells which rows are
    /// on screen, so a tile keeps its number at every scroll position.
    pub fn legend_grid(&self) -> Option<LegendGrid> {
        self.label([0.0, 0.0, 0.32, 0.06], "日常传奇赛事")?;
        self.label([0.03, 0.82, 0.2, 0.87], "返回")?;
        let [top, bottom] = self.legend_thumb()?;
        let len = bottom - top;
        // Of the hidden part, the share above the thumb is scrolled away.
        let offset = if len < 1.0 { top / (1.0 - len) * (PAGE / len - PAGE) } else { 0.0 };
        let size = [f64::from(self.frame.width), f64::from(self.frame.height)];
        let mut tiles = Vec::new();
        for venue in self.boxes {
            let (x, y) = center(venue);
            let (x, y) = (f64::from(x) / size[0], f64::from(y) / size[1]);
            // The venue is centred below its tile. The artwork rarely is, and never
            // on the venue line.
            let Some(column) = COLUMNS.iter().position(|c| (c - x).abs() < 0.006) else {
                continue;
            };
            let named = venue.confident_text(0.90).is_some_and(|t| !t.starts_with("距离"));
            if !named || y - 0.1 < VIEW[0] || y + 0.015 > VIEW[1] {
                continue;
            }
            let row = (y + offset - FIRST) / ROW;
            if (row - row.round()).abs() > 0.2 || row < -0.2 {
                continue;
            }
            let slot = u8::try_from(row.round() as i64 * 3 + column as i64 + 1).ok()?;
            let point = ((COLUMNS[column] * size[0]) as i32, ((y - 0.05) * size[1]) as i32);
            if tiles.iter().any(|(s, _)| *s == slot) {
                return None;
            }
            tiles.push((slot, point));
        }
        tiles.sort_unstable();
        (tiles.len() >= 3).then_some(LegendGrid { tiles, at_bottom: bottom > 0.995 })
    }
}
