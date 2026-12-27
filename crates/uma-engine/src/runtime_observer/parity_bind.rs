//! Derive optional parity evidence from the same settled controls and OCR as ordinary routing.
use uma_brain::GameCatalog;
use uma_core::{Frame, SceneId};
use uma_vision::{OcrTextBox, is_green_button, is_white_button};

use super::{ObservedControls, daily_bind::rect_center};
use crate::daily_flow::DailyChoice;
use crate::flow::Point;
use crate::vision_prep_legacy::parse_prefixed_count;
use crate::vision_skill_shop::{SkillModal, settle_title, settle_titles};
use crate::{
    FreeGachaScanObs, LegendSortObservation, OwnedSideStoryObs,
    SortOrder, StoryTerminalState,
};

pub(super) struct Probe<'a> {
    pub frame: &'a Frame,
    pub boxes: &'a [OcrTextBox],
    pub confidence: f32,
}

impl Probe<'_> {
    fn labels(&self) -> impl Iterator<Item = &str> {
        self.boxes.iter().filter_map(|b| b.confident_text(self.confidence))
    }

    fn has(&self, labels: &[&str]) -> bool {
        self.labels().any(|t| labels.contains(&t))
    }

    fn count(&self, prefixes: &[&str]) -> Option<u8> {
        let mut hits = self.labels().filter_map(|t| parse_prefixed_count(t, prefixes));
        let first = hits.next()?;
        hits.all(|v| v == first).then_some(first)
    }

    /// Only a unique, legible button with a matching background can be a tap target.
    fn button(&self, labels: &[&str]) -> Option<Point> {
        let mut matches = self.boxes.iter().filter(|b| {
            b.confident_text(self.confidence).is_some_and(|s| labels.contains(&s))
                && (is_green_button(self.frame, b.rect_px) || is_white_button(self.frame, b.rect_px))
        });
        let hit = matches.next()?;
        matches.next().is_none().then(|| rect_center(hit.rect_px))
    }

    pub(super) fn bind(
        &self,
        scene: SceneId,
        c: &mut ObservedControls,
        catalog: Option<&GameCatalog>,
    ) {
        match scene {
            SceneId::GachaMain => self.gacha(c),
            SceneId::LegendRace => self.legend(c),
            SceneId::PresentsMissions => {
                c.parity.presents_claimed = self.has(&["无可领取的礼物", "礼物已全部领取"]);
                c.parity.missions_claimed = self.has(&["无可领取的任务奖励", "任务奖励已全部领取"]);
                // Individual claim receipts are owned by the two-part tracker.
                if (c.parity.presents_claimed || c.parity.missions_claimed)
                    && let Some(daily) = &mut c.daily
                {
                    daily.task_completed = false;
                }
            }
            SceneId::StoryReader => self.story(c),
            SceneId::SkillPurchase | SceneId::SkillEvolution => self.skills(c, catalog),
            SceneId::FactorConfirm | SceneId::FactorResult => self.summary(c),
            _ => {}
        }
    }

    fn skills(&self, c: &mut ObservedControls, catalog: Option<&GameCatalog>) {
        if let Some(shop) = &mut c.skill_shop {
            settle_titles(shop, catalog);
        }
        if let Some(SkillModal::Review(page)) = &mut c.skill_modal {
            for (title, &gold) in page.titles.iter_mut().zip(&page.gold) {
                settle_title(title, gold, catalog);
            }
        }
    }

    fn summary(&self, c: &mut ObservedControls) {
        c.parity.run_summary_eval_rank = self.labels().find_map(|t| {
            let rank = t.strip_prefix("评价等级")?.trim_start_matches(['：', ':', ' ']);
            (1..=5)
                .contains(&rank.len())
                .then_some(rank)
                .filter(|r| {
                    r.chars()
                        .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '+')
                })
                .map(String::from)
        });
        c.parity.run_summary_skills_learned = self.count(&["已获得技能数", "已习得技能数"]).map(usize::from);
        if let Some(f) = c.factor_screen.as_ref().filter(|f| !f.unreadable_row) {
            let mut factors = Vec::new();
            if f.blue_stat.is_some() && f.blue_stars > 0 {
                factors.push(format!("蓝{}★", f.blue_stars));
            }
            if f.red_tag.is_some() && f.red_stars > 0 {
                factors.push(format!("红{}★", f.red_stars));
            }
            if f.green_stars > 0 {
                factors.push(format!("绿{}★", f.green_stars));
            }
            if !f.white_factors.is_empty() {
                factors.push(format!("白×{}", f.white_factors.len()));
            }
            c.parity.run_summary_factors = (!factors.is_empty()).then(|| factors.join(" "));
        }
    }

    fn draw_cost(&self) -> Option<u32> {
        let mut quotes = self.labels().filter_map(|s| {
            ["招募消耗", "消耗宝石", "所需宝石"]
                .iter()
                .find_map(|k| s.strip_prefix(k))
        });
        let quote = quotes.next()?.trim_start_matches([' ', ':', '：']);
        if quotes.next().is_some() || !quote.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        quote.parse().ok()
    }

    fn gacha(&self, c: &mut ObservedControls) {
        let Some(d) = &c.daily else { return };
        if d.paid_retry_required || d.layout_issue.is_some() {
            return;
        }
        let mut free = c
            .daily_choices
            .iter()
            .flatten()
            .filter_map(|&(choice, pt)| (choice == DailyChoice::FreeDraw).then_some(pt));
        let first = free.next();
        let dialog = self.has(&["招募确认", "确认招募", "免费招募确认"]);
        c.parity.free_gacha = Some(FreeGachaScanObs {
            free_button: first.filter(|_| free.next().is_none()),
            confirm_dialog_open: dialog,
            confirm_says_free: dialog && self.has(&["免费", "免费招募", "免费招募确认"]),
            confirm_currency_cost: self.draw_cost(),
            confirm_button: d.confirm_button,
            next_banner_button: c.daily_choices.iter().flatten().find_map(|&(choice, p)| {
                (choice == DailyChoice::NextBanner).then_some(p)
            }),
            ..Default::default()
        });
    }

    fn legend(&self, c: &mut ObservedControls) {
        let modal_open = self.has(&["排序设置", "排序条件"]);
        let on_runner_select = modal_open || self.has(&["选择出赛赛马娘", "选择参赛赛马娘"]);
        c.parity.legend_sort = Some(LegendSortObservation {
            frame_id: self.frame.frame_id,
            on_runner_select,
            modal_open,
            sort_button: self.button(&["排序", "显示设置"]),
            modal_confirm_button: self.button(&["确定", "确认"]),
            evaluation_option: self.button(&["评价分数", "评价值"]),
            evaluation_selected: self.has(&["已选择评价分数", "已选择评价值"]),
            current_order: match (self.has(&["升序"]), self.has(&["降序"])) {
                (true, false) => SortOrder::Ascending,
                (false, true) => SortOrder::Descending,
                _ => SortOrder::Unknown,
            },
            order_toggle_button: self.button(&["升序", "降序"]),
        });
    }

    fn story(&self, c: &mut ObservedControls) {
        let terminal = if self.has(&["全部剧情已读完"]) {
            Some(StoryTerminalState::AllComplete)
        } else if self.has(&["本分类已读完"]) {
            Some(StoryTerminalState::CategoryComplete)
        } else if self.has(&["章节完成", "本章已读完"]) {
            Some(StoryTerminalState::ChapterRead)
        } else if c.standalone.story_complete {
            Some(StoryTerminalState::AllComplete)
        } else if self.has(&["剧情未解锁", "章节未解锁"]) {
            Some(StoryTerminalState::LockedChapter)
        } else {
            None
        };
        let confirm_modal_button = self.button(&["确认阅读", "开始阅读"]);
        let entries: Vec<_> = [("阅读未读剧情", false), ("阅读领取胡萝卜", true)]
            .into_iter()
            .filter_map(|(label, reward)| {
                Some(crate::SideStoryEntry {
                    target: self.button(&[label])?,
                    has_unclaimed_carrot: reward,
                    unread: !reward,
                    locked: false,
                })
            })
            .collect();
        let story = c.parity.side_story.get_or_insert_with(|| OwnedSideStoryObs {
            frame_id: self.frame.frame_id,
            ..Default::default()
        });
        story.terminal = terminal;
        story.entries = entries;
        story.confirm_modal_button = confirm_modal_button;
        if story.entries.is_empty() && story.confirm_modal_button.is_none() {
            let playback = &mut c.parity.story_navigation.playback;
            *playback = playback.or(c.standalone.skip_story);
        }
    }
}

#[cfg(test)]
#[path = "parity_bind_tests.rs"]
mod tests;
