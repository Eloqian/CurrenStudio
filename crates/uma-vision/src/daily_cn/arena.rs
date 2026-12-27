//! CN team arena pages.
use super::{DailyPage, Point, center};
use crate::region::Crop;
use crate::{OcrTextBox, is_green_button};
use uma_core::StageRect;

impl DailyPage<'_> {
    /// Arena points shown in the header.
    pub fn arena_rp(&self) -> Option<u32> {
        self.gauge(0.0516, 0.593)
    }

    /// Five pills, filled from the left. The number beside them is small enough
    /// for "1/5" to be read as "175".
    fn gauge(&self, y: f64, left: f64) -> Option<u32> {
        let mut filled = 0;
        for i in 0..5 {
            let x = left + 0.0427 * f64::from(i);
            let r = self.area([x - 0.006, y - 0.002, x + 0.006, y + 0.002])?;
            let crop = Crop::new(self.frame, r)?;
            let [r, g, b] = crop.rgb(r.width / 2, r.height / 2);
            if b > 200. && b - r > 120. {
                if filled != i {
                    return None;
                }
                filled += 1;
            } else if r.max(g).max(b) > 110. || b - r > 30. {
                return None;
            }
        }
        Some(filled)
    }

    /// Both teams of the chosen match. Going on spends nothing yet.
    pub fn arena_versus(&self) -> Option<Point> {
        self.label([0.0, 0.0, 0.25, 0.05], "团队竞技场")?;
        self.label([0.03, 0.82, 0.2, 0.87], "返回")?;
        let next = self.label([0.35, 0.82, 0.65, 0.88], "继续")?;
        is_green_button(self.frame, next.rect_px).then(|| center(next))
    }

    /// The item dialog. Its entry button spends arena points and nothing else.
    pub fn arena_items(&self) -> Option<Point> {
        self.label([0.35, 0.24, 0.65, 0.28], "选择道具")?;
        self.label([0.08, 0.69, 0.48, 0.74], "取消")?;
        // Nothing is picked while the dialog still asks for an item.
        self.label([0.35, 0.33, 0.65, 0.36], "请选择道具")?;
        // The amount itself is often too small to read. The game has one price.
        let paid_in_points = self.boxes.iter().any(|b| {
            let text = b.confident_text(0.85).unwrap_or_default();
            self.area([0.55, 0.71, 0.88, 0.74]).is_some_and(|r| b.centered_in(r))
                && text.split_whitespace().collect::<String>().starts_with("竞技值消耗")
        });
        if !paid_in_points || self.gauge(0.668, 0.3514)? == 0 {
            return None;
        }
        let enter = ["参赛！", "参赛!", "参赛"]
            .iter()
            .find_map(|s| self.label([0.52, 0.68, 0.92, 0.72], s))?;
        is_green_button(self.frame, enter.rect_px).then(|| center(enter))
    }

    /// The lobby while the week is being counted, on Mondays before 5:00. It still shows its match button.
    /// The page is not recorded yet, so all its known texts are asked for.
    pub fn arena_closed(&self) -> bool {
        self.label([0.28, 0.59, 0.75, 0.72], "团队赛事").is_some()
            && self.label([0.25, 0.31, 0.77, 0.45], "统计中").is_some()
            && self.label([0.27, 0.43, 0.74, 0.51], "统计期间").is_some()
    }

    /// The one way forward through a match that is already paid for or past the week's result,
    /// with a number for its page.
    pub fn arena_advance(&self) -> Option<(u8, Point)> {
        let next = |b: [f64; 4], t: &str| self.label(b, t).map(center);
        let play = || {
            self.label([0.0, 0.0, 0.25, 0.05], "团队竞技场")?;
            next([0.3, 0.92, 0.7, 0.96], "查看各赛事结果")
        };
        // The first page with the short version off. The switch is free and turns it into the page above.
        // Not recorded yet, so all its known texts are asked for.
        let long_version = || {
            self.label([0.0, 0.0, 0.25, 0.05], "团队竞技场")?;
            self.label([0.2, 0.89, 0.5, 0.98], "前往比赛")?;
            self.label([0.51, 0.89, 0.81, 0.98], "查看结果")?;
            next([0.35, 0.78, 0.65, 0.875], "缩短版：关")
        };
        // The class for the new week, shown once on entering. Not recorded yet either.
        let class_result = || {
            let heading = self.area([0.25, 0.23, 0.77, 0.45])?;
            self.boxes.iter().filter(|b| b.centered_in(heading)).filter_map(|b| b.confident_text(0.90)).any(|t| {
                ["保持段位", "段位升级", "段位下降"].contains(&t.trim_end_matches(['!', '！']))
            }).then_some(())?;
            let button = self.label([0.28, 0.80, 0.72, 0.89], "继续")?;
            is_green_button(self.frame, button.rect_px).then(|| center(button))
        };
        let results = || {
            self.label([0.25, 0.01, 0.77, 0.085], "赛事结束")?;
            self.label([0.05, 0.63, 0.25, 0.665], "第5场比赛")?;
            next([0.35, 0.84, 0.65, 0.89], "继续")
        };
        let gifts = || {
            self.label([0.3, 0.07, 0.72, 0.14], "获胜奖励")?;
            next([0.35, 0.90, 0.65, 0.945], "继续")
        };
        let high_score = || {
            if crate::universal_modal::has_protected_modal_text(self.boxes) {
                return None;
            }
            self.says([0.20, 0.25, 0.85, 0.42], "最高分更新").then_some(())?;
            let score = self.area([0.20, 0.44, 0.85, 0.58])?;
            self.boxes.iter().any(|b| {
                b.centered_in(score)
                    && b.confident_text(0.90).is_some_and(|t| {
                        t.to_ascii_lowercase().ends_with("pt")
                            && t.bytes().any(|c| c.is_ascii_digit())
                    })
            }).then_some(())?;
            let r = self.area([0.40, 0.80, 0.60, 0.90])?;
            Some(((r.x + r.width / 2) as i32, (r.y + r.height / 2) as i32))
        };
        play()
            .map(|p| (1, p))
            .or_else(|| results().map(|p| (2, p)))
            .or_else(|| self.arena_leave().map(|p| (3, p)))
            .or_else(|| gifts().map(|p| (4, p)))
            .or_else(|| high_score().map(|p| (5, p)))
            .or_else(|| long_version().map(|p| (6, p)))
            .or_else(|| class_result().map(|p| (7, p)))
    }

    /// The skip button of a film between the races. Other films have one too, so the caller must know
    /// that a match is under way.
    pub fn arena_skip(&self) -> Option<Point> {
        crate::chrome::skip_icon_at(self.frame, self.mapper, crate::chrome::SLOT_ARENA)
    }

    /// The outlined caption of the green button is not readable. The page is known
    /// by the fans its runners gained. The button stands alone when a gift follows,
    /// and otherwise mirrors the readable one on its left.
    fn arena_leave(&self) -> Option<Point> {
        self.label([0.0, 0.0, 0.25, 0.05], "团队竞技场")?;
        let list = self.area([0.03, 0.48, 0.97, 0.87])?;
        let gained = |b: &&OcrTextBox| {
            let text = b.confident_text(0.90).unwrap_or_default();
            b.centered_in(list) && text.starts_with('+') && text.ends_with('人')
        };
        if self.boxes.iter().filter(gained).count() < 5 {
            return None;
        }
        let next = match self.label([0.1, 0.91, 0.45, 0.97], "再次参赛") {
            Some(again) => StageRect {
                x: self.frame.width.checked_sub(again.rect_px.x + again.rect_px.width)?,
                ..again.rect_px
            },
            None => self.area([0.41, 0.93, 0.59, 0.957])?,
        };
        is_green_button(self.frame, next)
            .then_some(((next.x + next.width / 2) as i32, (next.y + next.height / 2) as i32))
    }

    /// Three opponents, each with a readable team score.
    pub fn arena_opponents(&self) -> Option<[Point; 3]> {
        self.label([0.38, 0.14, 0.62, 0.18], "选择对战对手")?;
        let row = |top: f64| {
            let score = self.line([0.09, top + 0.105, 0.30, top + 0.145])?;
            (score.len() >= 4 && score.bytes().all(|b| b.is_ascii_digit())).then_some(())?;
            let r = self.area([0.05, top, 0.95, top + 0.16])?;
            Some(((r.x + r.width / 2) as i32, (r.y + r.height / 2) as i32))
        };
        Some([row(0.182)?, row(0.393)?, row(0.604)?])
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_page::Page;
    use uma_core::SceneId;

    #[test]
    fn high_score_overlay_advances_in_team_trials_unless_protected() {
        let mut page = Page::blank();
        page.read("最高分更新！", [236, 408, 310, 58], 0.987);
        page.read("第588名", [214, 516, 288, 64], 0.999);
        page.read("1,525,717 pt", [213, 629, 306, 55], 0.998);
        page.with(|p| {
            assert_eq!(p.scene(), Some(SceneId::TeamTrials));
            assert_eq!(p.arena_advance(), Some((5, (360, 1088))));
        });
        page.read("消耗宝石", [240, 700, 140, 32], 0.99);
        page.with(|p| assert_eq!(p.arena_advance(), None));
    }

    /// A page from its texts, without the one at `missing`.
    fn page(texts: &[(&str, [u32; 4])], missing: Option<usize>) -> Page {
        let mut page = Page::blank();
        for (i, &(text, at)) in texts.iter().enumerate() {
            if missing != Some(i) {
                page.read(text, at, 0.99);
            }
        }
        page
    }

    #[test]
    fn the_short_version_is_switched_on_from_its_own_page_only() {
        let texts = [
            ("团队竞技场", [21, 13, 110, 32]),
            ("缩短版：关", [309, 1052, 101, 26]),
            ("前往比赛", [195, 1180, 120, 36]),
            ("查看结果", [415, 1180, 120, 36]),
        ];
        page(&texts, None).with(|p| {
            assert_eq!(p.scene(), Some(SceneId::TeamTrials));
            assert_eq!(p.arena_advance(), Some((6, (359, 1065))));
        });
        for missing in 0..texts.len() {
            page(&texts, Some(missing)).with(|p| assert_eq!(p.arena_advance(), None, "{missing}"));
        }
        let on = [texts[0], ("缩短版：开", texts[1].1), ("查看各赛事结果", [257, 1189, 210, 36])];
        page(&on, None).with(|p| assert_eq!(p.arena_advance(), Some((1, (362, 1207)))));
    }

    #[test]
    fn the_weekly_class_page_is_turned_by_its_green_button() {
        for heading in ["保持段位", "段位升级！", "段位下降"] {
            let texts = [(heading, [270, 480, 180, 50]), ("继续", [320, 1064, 80, 38])];
            let mut green = page(&texts, None);
            green.paint([230, 1045, 260, 75], [130, 210, 30]);
            green.with(|p| {
                assert_eq!(p.scene(), Some(SceneId::TeamTrials));
                assert_eq!(p.arena_advance(), Some((7, (360, 1083))));
            });
            page(&texts, None).with(|p| assert_eq!(p.arena_advance(), None));
            for missing in 0..texts.len() {
                let mut part = page(&texts, Some(missing));
                part.paint([230, 1045, 260, 75], [130, 210, 30]);
                part.with(|p| assert_eq!(p.arena_advance(), None));
            }
        }
    }

    #[test]
    fn the_lobby_is_closed_only_while_it_says_so() {
        let texts = [
            ("团队赛事", [300, 829, 120, 32]),
            ("统计中", [300, 460, 120, 50]),
            ("统计期间", [300, 585, 120, 29]),
        ];
        page(&texts, None).with(|p| {
            assert!(p.arena_closed());
            assert_eq!(p.scene(), Some(SceneId::TeamTrials));
        });
        for missing in 0..texts.len() {
            page(&texts, Some(missing)).with(|p| assert!(!p.arena_closed() && p.scene().is_none(), "{missing}"));
        }
    }
}
