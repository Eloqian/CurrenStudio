//! Static calibration failures are distinct from controls missing on a single frame.
use std::collections::HashMap;

use super::{
    DailyChoiceKindSpec as Choice, DailyLayoutIssue, DailySceneLayout, DailyTaskKind as Task,
    OwnedDailyObservation, SceneId,
};
use crate::SceneControlLayout;

pub(super) fn uncalibrated_task(scene: SceneId, layout: Option<&DailySceneLayout>) -> Option<Task> {
    if super::cn::READS.contains(&scene) {
        return None;
    }
    let receipt = layout
        .and_then(|l| l.receipt_modal.as_ref())
        .map(|r| r.token_prefix.trim());
    match scene {
        SceneId::TeamTrials
            if layout.is_none_or(|l| {
                l.rp_region.is_none()
                    || !l
                        .activities
                        .iter()
                        .any(|a| matches!(a.cue, super::activities::Cue::GiftOpponent { .. }))
                        && !l
                            .choices
                            .iter()
                            .any(|c| matches!(c.choice, Choice::Opponent { .. }))
            }) =>
        {
            Some(Task::TeamTrials)
        }
        SceneId::LegendRace
            if layout.is_none_or(|l| {
                l.tickets_region.is_none()
                    || !l
                        .choices
                        .iter()
                        .any(|c| matches!(c.choice, Choice::Legend { .. }))
            }) =>
        {
            Some(Task::LegendRace)
        }
        SceneId::GachaMain
            if receipt != Some("gacha")
                || layout.is_none_or(|l| {
                    l.banner_identity.is_none()
                        || l.draw_count.is_none()
                        || l.zero_ticket_indicator.is_none()
                        || l.free_draw_indicator.is_none()
                        || !l
                            .choices
                            .iter()
                            .any(|s| matches!(s.choice, Choice::FreeDraw))
                }) =>
        {
            Some(Task::FreeGacha)
        }
        SceneId::LimitedShop
            if receipt != Some("shop")
                || layout.is_none_or(|l| l.sale.is_none() || l.shop_rows.is_empty()) =>
        {
            Some(Task::LimitedShop)
        }
        SceneId::StaminaRecovery if receipt != Some("recovery") => Some(Task::TeamTrials),
        _ if layout.is_some_and(|l| l.is_selection_page && l.choices.is_empty()) => match scene {
            SceneId::DailyRace => Some(Task::DailyRaces),
            SceneId::ClubHall => Some(Task::ClubShoes),
            _ => None,
        },
        _ => None,
    }
}

/// Avoid entering an unsupported task and depending on a second, possibly missing, Home control.
pub(in crate::runtime_observer) fn check_entry(
    obs: &mut OwnedDailyObservation,
    target: SceneId,
    layouts: &HashMap<SceneId, SceneControlLayout>,
) {
    if !matches!(obs.scene, SceneId::Home | SceneId::DailyMenu) {
        return;
    }
    obs.layout_issue = gap(layouts, target).map(DailyLayoutIssue::Uncalibrated);
}

fn gap(layouts: &HashMap<SceneId, SceneControlLayout>, target: SceneId) -> Option<Task> {
    if super::cn::READS.contains(&target) {
        return None;
    }
    let daily = |scene| layouts.get(&scene).and_then(|l| l.daily.as_ref());
    if daily(target).is_none() {
        match target {
            SceneId::DailyRace => return Some(Task::DailyRaces),
            SceneId::ClubHall => return Some(Task::ClubShoes),
            SceneId::PresentsMissions => return Some(Task::PresentsAndMissions),
            _ => {}
        }
    }
    if target == SceneId::GachaMain
        && daily(SceneId::GachaResult)
            .is_none_or(|l| l.banner_identity.is_none() || l.draw_count.is_none())
    {
        return Some(Task::FreeGacha);
    }
    uncalibrated_task(target, daily(target))
}

impl crate::DefaultFrameObserver {
    /// A missing target is never a permission to use the generic races entry.
    pub fn daily_layout_available(&self, kind: Task) -> bool {
        let target = kind.entry_scene();
        gap(&self.layouts, target).is_none()
    }
}
