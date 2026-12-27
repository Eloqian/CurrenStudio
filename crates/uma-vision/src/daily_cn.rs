//! Foreground navigation in the CN daily hub. Each card owns its own
//! counter. A number on the other card cannot authorize an entry.
mod arena;
mod club;
mod legend;
mod race;
mod recruit;
mod shop;
#[cfg(test)]
mod test_page;
use crate::{AnchoredRegion, OcrTextBox, is_green_button, is_white_button};
use uma_core::{AnchorZone, Frame, SceneId, StageRect, ViewportMapper};

pub struct DailyPage<'a> {
    pub frame: &'a Frame,
    pub mapper: &'a ViewportMapper,
    pub boxes: &'a [OcrTextBox],
}

pub type Point = (i32, i32);

pub struct MissionStrip {
    pub selected: usize,
    pub tabs: Vec<Point>,
    pub button: Point,
    pub claimable: bool,
}

pub fn center(b: &OcrTextBox) -> Point {
    let r = b.rect_px;
    ((r.x + r.width / 2) as i32, (r.y + r.height / 2) as i32)
}

impl DailyPage<'_> {
    pub fn area(&self, corners: [f64; 4]) -> Option<StageRect> {
        AnchoredRegion {
            corners,
            zone: AnchorZone::Scale,
        }
        .pixels(self.mapper)
    }

    pub fn label(&self, band: [f64; 4], text: &str) -> Option<&OcrTextBox> {
        let r = self.area(band)?;
        let mut hits = self
            .boxes
            .iter()
            .filter(|b| b.centered_in(r) && b.confident_text(0.90) == Some(text));
        let hit = hits.next()?;
        hits.next().is_none().then_some(hit)
    }

    /// Whether a text in the band contains these words. Sentences come with changing punctuation.
    fn says(&self, band: [f64; 4], words: &str) -> bool {
        self.area(band).is_some_and(|r| {
            self.boxes.iter().any(|b| b.centered_in(r) && b.confident_text(0.90).is_some_and(|t| t.contains(words)))
        })
    }

    /// One printed line, however many fragments the reader split it into.
    pub fn line(&self, band: [f64; 4]) -> Option<String> {
        let r = self.area(band)?;
        let mut parts: Vec<_> = self.boxes.iter().filter(|b| b.centered_in(r)).collect();
        parts.sort_by_key(|b| b.rect_px.x);
        let text = parts.into_iter().map(|b| b.confident_text(0.90)).collect::<Option<String>>()?;
        Some(text.split_whitespace().collect()).filter(|s: &String| !s.is_empty())
    }

    /// CN ticket counters have a current and maximum amount, not a price.
    pub fn remaining(&self, band: [f64; 4]) -> Option<u32> {
        let r = self.area(band)?;
        let mut labels = self.boxes.iter().filter(|b| b.centered_in(r));
        let text = labels.next()?.confident_text(0.90)?;
        if labels.next().is_some() {
            return None;
        }
        let (available, capacity) = text.split_once(['/', '／'])?;
        let amount = |s: &str| {
            let s = s.trim();
            (s.len() <= 2 && s.bytes().all(|c| c.is_ascii_digit()))
                .then(|| s.parse::<u32>().ok())?
        };
        let (n, max) = (amount(available)?, amount(capacity)?);
        (max > 0 && n <= max).then_some(n)
    }

    /// Daily pages without a template: dialogs over a blurred parent page.
    pub fn scene(&self) -> Option<SceneId> {
        if self.schedule().is_some() || self.event_back().is_some() {
            Some(SceneId::DailyMenu)
        } else if self.race_detail().is_some()
            || self.runner_list().is_some()
            || self.quick_entry().is_some()
        {
            Some(SceneId::DailyRace)
        } else if self.shop_menu().is_some() || self.sale_page().is_some() {
            Some(SceneId::LimitedShop)
        } else if self.legend_grid().is_some()
            || self.legend_races().is_some()
            || self.legend_detail().is_some()
            || self.legend_lineup().is_some()
            || self.legend_advance().is_some()
        {
            Some(SceneId::LegendRace)
        } else if self.arena_opponents().is_some()
            || self.arena_versus().is_some()
            || self.arena_items().is_some()
            || self.arena_advance().is_some()
            || self.arena_closed()
        {
            Some(SceneId::TeamTrials)
        } else if self.recruit_confirm().is_some() {
            Some(SceneId::GachaMain)
        } else if self.club_hall() || self.club_dialog() {
            Some(SceneId::ClubHall)
        } else {
            None
        }
    }

    /// As `scene`, plus the films that name no page of their own and belong to the task on `owner`.
    pub fn scene_during(&self, owner: Option<SceneId>) -> Option<SceneId> {
        self.scene().or_else(|| {
            let film = match owner? {
                SceneId::GachaMain => self.recruit_advance().is_some(),
                SceneId::TeamTrials => self.arena_skip().is_some(),
                _ => false,
            };
            film.then_some(owner?)
        })
    }

    /// The building in the bottom bar. Its caption is often covered by the animation, so the
    /// captions at both ends of the same bar also locate it.
    pub fn home(&self) -> Option<Point> {
        let middle = [0.42, 0.955, 0.58, 0.995];
        self.label(middle, "主页").map(center).or_else(|| {
            self.label([0.01, 0.955, 0.19, 0.995], "强化编成")?;
            self.label([0.81, 0.955, 0.97, 0.995], "招募")?;
            let r = self.area(middle)?;
            Some(((r.x + r.width / 2) as i32, (r.y + r.height / 2) as i32))
        })
    }

    pub fn schedule(&self) -> Option<[Point; 2]> {
        self.label([0.39, 0.58, 0.76, 0.64], "日常安排")?;
        let daily = self.label([0.10, 0.76, 0.47, 0.81], "日常赛事")?;
        let legend = self.label([0.54, 0.76, 0.90, 0.81], "传奇赛事")?;
        if ![daily, legend]
            .iter()
            .all(|b| is_white_button(self.frame, b.rect_px))
            || crate::universal_modal::has_protected_modal_text(self.boxes)
        {
            return None;
        }
        Some([center(daily), center(legend)])
    }

    /// The menu of running race events: the league card and the way back.
    pub fn event_back(&self) -> Option<Point> {
        self.label([0.46, 0.59, 0.68, 0.63], "赛事活动")?;
        let league = self.label([0.17, 0.755, 0.42, 0.80], "群英联赛")?;
        let back = self.label([0.1, 0.845, 0.27, 0.89], "返回")?;
        is_white_button(self.frame, league.rect_px).then(|| center(back))
    }


    pub fn arena_entry(&self) -> Option<Point> {
        self.label([0.12, 0.81, 0.45, 0.87], "日常安排")?;
        let arena = self.label([0.12, 0.69, 0.45, 0.75], "团队竞技场")?;
        self.label([0.55, 0.69, 0.88, 0.75], "赛事活动")?;
        is_white_button(self.frame, arena.rect_px).then(|| center(arena))
    }

    /// The current count and the completion caption must be on the same
    /// side. A missing or partially obscured ticket counter proves nothing.
    pub fn schedule_exhausted(&self, legend: bool) -> bool {
        let dx = if legend { 0.41 } else { 0. };
        self.schedule().is_some()
            && self.remaining([0.37 + dx, 0.64, 0.47 + dx, 0.68]) == Some(0)
            && self.boxes.iter().any(|b| {
                self.area([0.10 + dx, 0.735, 0.46 + dx, 0.77])
                    .is_some_and(|r| b.centered_in(r))
                    && b.confident_text(0.90).is_some_and(|s| {
                        s.split_whitespace()
                            .collect::<String>()
                            .trim_end_matches(['!', '！'])
                            == "本日内容已完成"
                    })
            })
    }

    /// The cart keeps bouncing, so either line of its two-line caption counts.
    pub fn shop_entry(&self) -> Option<Point> {
        self.label([0.01, 0.94, 0.19, 1.0], "强化编成")?;
        let r = self.area([0.27, 0.86, 0.42, 0.91])?;
        let caption = self.boxes.iter().filter(|b| b.centered_in(r)).find(|b| {
            b.confident_text(0.90).is_some_and(|t| ["商店", "已开放"].iter().any(|s| t.contains(s)))
        })?;
        Some(center(caption))
    }

    pub fn missions_entry(&self) -> Option<Point> {
        self.label([0.01, 0.94, 0.19, 1.0], "强化编成")?;
        self.label([0.81, 0.94, 0.97, 1.0], "招募")?;
        self.label([0.70, 0.81, 0.96, 0.90], "养成")?;
        let tile = self.area([0.87, 0.613, 0.94, 0.661])?;
        let crop = crate::region::Crop::new(self.frame, tile)?;
        // The clipboard has a red checkmark on white paper. The gift
        // immediately below it has a vertical ribbon through the centre.
        let mut red = [0; 3];
        let mut paper = 0;
        for y in 0..tile.height {
            for x in 0..tile.width {
                let [r, g, b] = crop.rgb(x, y);
                if r > 170. && g < 125. && b < 125. {
                    let band = x * 10 / tile.width;
                    if (2..8).contains(&band) {
                        red[((band - 2) / 2) as usize] += 1;
                    }
                } else if r.min(g).min(b) > 230. {
                    paper += 1;
                }
            }
        }
        let area = tile.width * tile.height;
        (red.iter().all(|n| n * 150 > area) && paper * 3 > area).then_some((
            (tile.x + tile.width / 2) as i32,
            (tile.y + tile.height / 2) as i32,
        ))
    }

    pub fn gifts(&self) -> Option<(Point, Option<Point>, bool)> {
        self.label([0.27, 0.02, 0.73, 0.08], "礼物箱")?;
        self.label([0.56, 0.08, 0.94, 0.13], "领取记录")?;
        let close = self.label([0.08, 0.89, 0.49, 0.96], "关闭")?;
        let claim = self.label([0.52, 0.89, 0.94, 0.96], "一键领取")?;
        if !is_white_button(self.frame, close.rect_px) {
            return None;
        }
        let empty = self
            .label([0.20, 0.41, 0.80, 0.55], "无可领取的礼物")
            .is_some();
        let active = is_green_button(self.frame, claim.rect_px);
        (empty != active).then(|| (center(close), active.then(|| center(claim)), empty))
    }

    pub fn missions(&self) -> Option<MissionStrip> {
        self.label([0., 0., 0.22, 0.06], "任务")?;
        if self.line([0.02, 0.36, 0.26, 0.40])? != "日常" {
            return None;
        }
        let mut selected = None;
        // The entire strip is redistributed when there is no limited tab.
        // Require the centre of Main in its corresponding column.
        let columns = if self.label([0.46, 0.36, 0.54, 0.40], "主要").is_some() {
            3
        } else {
            4
        };
        let mut tabs = Vec::with_capacity(columns);
        let width = 0.956 / columns as f64;
        for (i, title) in ["日常", "主要", "称号", "限定"]
            .iter()
            .take(columns)
            .enumerate()
        {
            let left = 0.022 + i as f64 * width;
            let band = [left + width * 0.25, 0.36, left + width * 0.75, 0.40];
            if i > 0 {
                self.label(band, title)?;
            }
            let rect = self.area(band)?;
            tabs.push((
                (rect.x + rect.width / 2) as i32,
                (rect.y + rect.height / 2) as i32,
            ));
            // Sample the tab interior, excluding the notification badge and
            // the neighbouring tab. Padding the entire tab includes the paper.
            let fill = self.area([left + 0.035, 0.373, left + 0.066, 0.388])?;
            if is_green_button(self.frame, fill) && selected.replace(i).is_some() {
                return None;
            }
        }
        let claim = self.label([0.30, 0.81, 0.70, 0.88], "一键领取")?;
        let claimable = is_green_button(self.frame, claim.rect_px);
        if !claimable {
            // The disabled button is still green but dim. Loss of the
            // bright fill alone cannot establish an empty mission tab.
            let r = self.area([0.325, 0.829, 0.39, 0.86])?;
            let crop = crate::region::Crop::new(self.frame, r)?;
            let dim = crate::color_probe::samples(&crop)
                .filter(|&rgb| {
                    let v = crate::color_probe::hsv(rgb);
                    (65.0..=125.0).contains(&v.h_deg) && v.s >= 0.45 && (0.25..0.65).contains(&v.v)
                })
                .count();
            if dim < 360 {
                return None;
            }
        }
        Some(MissionStrip {
            selected: selected?,
            tabs,
            button: center(claim),
            claimable,
        })
    }
}
