//! CN daily race pages behind the ticket counter.
use super::{DailyPage, Point, center};
use crate::{OcrTextBox, is_green_button, is_white_button};
use uma_core::{DailyRaceKind, StageRect};

/// Ascending. The list itself is shown from the hardest race down.
const GRADES: [&str; 4] = ["简单", "普通", "困难", "高难"];

fn race_kind(name: &str) -> Option<DailyRaceKind> {
    match name {
        "月光奖" => Some(DailyRaceKind::Money),
        "木星杯" => Some(DailyRaceKind::Sp),
        _ => None,
    }
}

/// The dialog for one race. Its green button only opens the runner list.
pub struct RaceDetail {
    pub kind: DailyRaceKind,
    pub level: u8,
    pub enter: Point,
    pub cancel: Point,
    /// Switch for spending several tickets in one entry, with its current state.
    pub multi: Option<(bool, Point)>,
}

/// One row of the race list. A locked race is shown but cannot be entered.
pub struct RaceRow {
    pub kind: DailyRaceKind,
    pub level: u8,
    pub open: bool,
    pub at: Point,
}

/// The quantity dialog, which spends `quantity` of the `held` tickets.
pub struct QuickEntry {
    pub quantity: u32,
    pub held: u32,
    pub enter: Point,
    pub cancel: Point,
    pub minus: Point,
    pub plus: Point,
}

/// "9/9 > 0/9" is often read as one run of digits. The known quantity leaves
/// a single way to split it.
pub(super) fn held_tickets(run: &str, quantity: u32) -> Option<u32> {
    let mut fits = (quantity..=20).filter(|held| {
        (1..=20).any(|cap| run == format!("{held}/{cap}{}/{cap}", held - quantity))
    });
    let held = fits.next()?;
    fits.next().is_none().then_some(held)
}

impl DailyPage<'_> {
    /// The cost repeats the quantity in tiny print, where a lone digit reads with little
    /// confidence. It only has to agree with the quantity already read, never to supply it.
    fn states_cost(&self, band: [f64; 4], quantity: u32) -> Option<bool> {
        let r = self.area(band)?;
        let mut parts: Vec<_> = self.boxes.iter().filter(|b| b.centered_in(r)).collect();
        parts.sort_by_key(|b| b.rect_px.x);
        parts.first()?.confident_text(0.90)?;
        let text: String = parts.iter().flat_map(|b| b.text.split_whitespace()).collect();
        Some(text == format!("消耗{quantity}"))
    }

    pub fn quick_entry(&self) -> Option<QuickEntry> {
        self.label([0.35, 0.3, 0.65, 0.35], "一键参赛")?;
        let quantity = self.remaining([0.4, 0.485, 0.6, 0.53])?;
        let run = self.line([0.5, 0.545, 0.75, 0.58])?;
        if !self.states_cost([0.6, 0.655, 0.82, 0.685], quantity)? {
            return None;
        }
        let enter = ["参赛！", "参赛!", "参赛"]
            .iter()
            .find_map(|s| self.label([0.52, 0.62, 0.92, 0.665], s))?;
        let cancel = self.label([0.08, 0.63, 0.48, 0.675], "取消")?;
        let button = |x0: f64, x1: f64| {
            let r = self.area([x0, 0.48, x1, 0.532])?;
            Some(((r.x + r.width / 2) as i32, (r.y + r.height / 2) as i32))
        };
        is_green_button(self.frame, enter.rect_px).then_some(())?;
        Some(QuickEntry {
            quantity,
            held: held_tickets(&run, quantity)?,
            enter: center(enter),
            cancel: center(cancel),
            minus: button(0.225, 0.325)?,
            plus: button(0.675, 0.775)?,
        })
    }

    pub fn race_detail(&self) -> Option<RaceDetail> {
        self.label([0.3, 0.03, 0.7, 0.08], "赛事详情")?;
        self.label([0.4, 0.12, 0.6, 0.15], "日常赛事")?;
        let kind = race_kind(&self.line([0.35, 0.17, 0.65, 0.215])?)?;
        let grade = self.line([0.35, 0.22, 0.65, 0.25])?;
        let level = GRADES.iter().position(|g| *g == grade)? as u8 + 1;
        let enter = ["参赛！", "参赛!", "参赛"]
            .iter()
            .find_map(|s| self.label([0.52, 0.9, 0.92, 0.95], s))?;
        let multi = self.area([0.37, 0.83, 0.63, 0.88]).and_then(|r| {
            let b = self.boxes.iter().find(|b| b.centered_in(r))?;
            let state = b.confident_text(0.90)?.strip_prefix("多次参赛")?;
            let on = match state.trim_start_matches([':', '：', ' ']) {
                "开" => true,
                "关" => false,
                _ => return None,
            };
            Some((on, center(b)))
        });
        let cancel = self.label([0.08, 0.9, 0.48, 0.95], "取消")?;
        is_green_button(self.frame, enter.rect_px).then(|| RaceDetail {
            kind,
            level,
            enter: center(enter),
            cancel: center(cancel),
            multi,
        })
    }

    /// Runner list for a daily race, on the runner the game already highlights.
    pub fn runner_list(&self) -> Option<(DailyRaceKind, u8, Point)> {
        self.label([0.0, 0.0, 0.32, 0.05], "选择参赛优俊少女")?;
        let title = self.line([0.13, 0.05, 0.6, 0.082])?;
        let (level, name) = GRADES
            .iter()
            .enumerate()
            .find_map(|(i, g)| Some((i as u8 + 1, title.strip_suffix(g)?)))?;
        let confirm = self.label([0.3, 0.81, 0.7, 0.88], "确定")?;
        is_green_button(self.frame, confirm.rect_px)
            .then(|| Some((race_kind(name)?, level, center(confirm))))?
    }

    /// Race banners with their own grade ribbon. A row clipped by the list edge
    /// has no readable ribbon and stays out until it is scrolled into view.
    pub fn difficulties(&self) -> Vec<RaceRow> {
        let Some(list) = self.area([0.05, 0.49, 0.36, 0.80]) else {
            return Vec::new();
        };
        let inside = |b: &&OcrTextBox| b.centered_in(list);
        let mut rows = Vec::new();
        for banner in self.boxes.iter().filter(inside) {
            let Some(kind) = banner.confident_text(0.90).and_then(race_kind) else {
                continue;
            };
            let (x, y) = center(banner);
            let height = banner.rect_px.height as i32;
            let level = self.boxes.iter().filter(inside).find_map(|b| {
                let (gx, gy) = center(b);
                let below = gy - y;
                let text = b.confident_text(0.85)?;
                (gx.abs_diff(x) < banner.rect_px.width / 2 && (height / 2..height * 2).contains(&below))
                    .then(|| GRADES.iter().position(|g| *g == text))?
            });
            // A locked row is covered by a dark plate, including its paper.
            let paper = StageRect {
                x: banner.rect_px.x + banner.rect_px.width * 5,
                width: banner.rect_px.width / 2,
                ..banner.rect_px
            };
            if let Some(level) = level {
                rows.push(RaceRow { kind, level: level as u8 + 1, open: is_white_button(self.frame, paper), at: (x, y) });
            }
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::held_tickets;
    use super::super::test_page::Page;

    #[test]
    fn a_faint_cost_digit_must_still_equal_the_quantity() {
        for (cost, accepted) in [("1", true), ("4", false), ("", false)] {
            let mut page = Page::blank();
            page.paint([420, 797, 260, 74], [100, 220, 30]);
            page.read("一键参赛", [294, 395, 133, 41], 0.99);
            page.read("1/1", [323, 631, 71, 40], 0.99);
            page.read("1/10/1", [387, 706, 124, 26], 0.95);
            page.read("参赛！", [471, 803, 79, 36], 0.99);
            page.read("取消", [162, 817, 80, 39], 0.99);
            page.read("消耗", [480, 839, 51, 27], 0.98);
            if !cost.is_empty() {
                page.read(cost, [531, 846, 18, 14], 0.63);
            }
            let read = page.with(|p| p.quick_entry().map(|q| (q.quantity, q.held)));
            assert_eq!(read, accepted.then_some((1, 1)), "{cost}");
        }
    }

    #[test]
    fn a_locked_race_keeps_its_place_in_the_list() {
        let mut page = Page::blank();
        // Texts and places of a recorded list. The plate over a locked row is not recorded.
        page.paint([0, 760, 720, 146], [90, 90, 90]);
        for (y, grade) in [(671, "高难"), (816, "困难")] {
            page.read("月光奖", [98, y, 96, 46], 0.99);
            page.read(grade, [123, y + 56, 48, 24], 0.89);
        }
        page.read("月光奖", [101, 964, 92, 42], 0.99);
        let rows = page.with(|p| p.difficulties().iter().map(|r| (r.level, r.open, r.at)).collect::<Vec<_>>());
        assert_eq!(rows, [(4, true, (146, 694)), (3, false, (146, 839))]);
    }

    #[test]
    fn ticket_arithmetic_must_agree_with_the_chosen_quantity() {
        assert_eq!(held_tickets("9/90/9", 9), Some(9));
        assert_eq!(held_tickets("5/91/9", 4), Some(5));
        assert_eq!(held_tickets("10/106/10", 4), Some(10));
        assert_eq!(held_tickets("9/90/9", 4), None);
        assert_eq!(held_tickets("9/9", 9), None);
    }
}
