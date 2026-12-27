//! Calibrated control and reward evidence used by the training rules.
#[cfg(test)]
mod event_tests;
mod modals;
mod race;
mod training;
pub use race::{RaceCalibration, RaceEvidence};
use super::*;
use uma_vision::{
    ButtonSpec, ColorMarker, HudObservation, OcrTextBox, TrainingProjection,
};

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct RuleControlLayout {
    /// Each probe positively identifies the restriction indicator for exactly this slot.
    pub only_training: [Option<ButtonSpec>; 5],
    pub unrestricted_training: Option<ButtonSpec>,
    pub illness_indicator: Option<ButtonSpec>,
    pub illness_indicator_variants: Vec<ButtonSpec>,
    pub healthy_indicator: Option<ButtonSpec>,
    pub healthy_indicator_variants: Vec<ButtonSpec>,
    pub goal_race_indicator: Option<ButtonSpec>,
    pub goal_race_indicator_variants: Vec<ButtonSpec>,
    pub race_button: Option<ButtonSpec>,
    pub race_button_variants: Vec<ButtonSpec>,
    pub alarm_button: Option<ButtonSpec>,
    pub alarm_remaining: Option<uma_vision::AnchoredRegion>,
    pub rest_button: Option<ButtonSpec>,
    pub rest_button_variants: Vec<ButtonSpec>,
    pub group_outing_button: Option<ButtonSpec>,
    pub outing_button: Option<ButtonSpec>,
    pub outing_button_variants: Vec<ButtonSpec>,
    pub event_title: Option<uma_vision::AnchoredRegion>,
    pub race: RaceCalibration,
    pub event_race_rank: Option<uma_vision::AnchoredRegion>,
    pub event_choice_span: Option<std::ops::Range<usize>>,
    pub choice_slots: Vec<ButtonSpec>,
    pub paid_race_indicators: Vec<ButtonSpec>,
    pub rank_overlay_tap: Option<uma_vision::AnchoredRegion>,
    pub training_badges: [RuleTileBadges; 5],
    pub factor_result: Option<uma_vision::FactorResultLayout>,
    pub factor_list: Option<uma_vision::factor_scan::FactorListLayout>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct RuleTileBadges {
    pub low_bonds: Vec<ColorMarker>,
    pub hints: Vec<ColorMarker>,
}

fn reward(
    tile: &TrainingProjection,
    badges: &RuleTileBadges,
    failure_rate: Option<u8>,
    frame: &Frame,
    mapper: &ViewportMapper,
) -> Option<RuleTraining> {
    let count = |markers: &[ColorMarker]| {
        if markers.is_empty() {
            return None;
        }
        markers.iter().try_fold(0u8, |n, marker| {
            n.checked_add(u8::from(marker.observe(frame, mapper)?))
        })
    };
    let [a, b, c, d, e] = tile.stat_gains;
    Some(RuleTraining {
        gains: [a?, b?, c?, d?, e?],
        skill_points: tile.skill_pt_gain?,
        low_bonds: count(&badges.low_bonds)?,
        hints: count(&badges.hints)?,
        rainbows: u8::try_from(tile.rainbow_count?).ok()?,
        failure_rate,
    })
}

fn confident_in_rect(b: &OcrTextBox, r: uma_core::StageRect, confidence: f32) -> bool {
    b.centered_in(r) && b.confident_text(confidence).is_some()
}

impl RuleControlLayout {
    /// A compulsory race day has the skills and the race side by side. On any other
    /// day the race button lies lower and the skills are on the right.
    pub(super) fn race_day_buttons(
        &self, skills: &[ButtonSpec], frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox], confidence: f32,
    ) -> bool {
        let probe = |spec: &ButtonSpec| uma_vision::probe_button(frame, mapper, spec, boxes, confidence);
        let Some(row) = skills.iter().find_map(probe).map(|hit| hit.bounds_px) else { return false };
        self.race_button_variants.iter().filter_map(probe)
            .any(|race| (row.y..row.y + row.height).contains(&race.tap_center.1))
    }

    pub(super) fn observe(
        &self,
        controls: &mut ObservedControls,
        hud: &HudObservation,
        frame: &Frame,
        mapper: &ViewportMapper,
        boxes: &[OcrTextBox],
        confidence: f32,
    ) {
        let probe =
            |spec: &ButtonSpec| uma_vision::probe_button(frame, mapper, spec, boxes, confidence);
        let probe_any = |primary: &Option<ButtonSpec>, variants: &[ButtonSpec]| {
            primary
                .as_ref()
                .and_then(probe)
                .or_else(|| variants.iter().find_map(probe))
        };
        let present = |spec: &Option<ButtonSpec>| spec.as_ref().and_then(probe).is_some();
        let mut restrictions = self
            .only_training
            .iter()
            .enumerate()
            .filter(|(_, spec)| present(spec))
            .map(|(i, _)| TrainingRestriction::Only(i as u8))
            .chain(
                present(&self.unrestricted_training).then_some(TrainingRestriction::Unrestricted),
            );
        let first = restrictions.next();
        controls.restriction_conflict = restrictions.next().is_some();
        if !controls.restriction_conflict {
            controls.restriction = first;
        }

        let illness_hit = probe_any(&self.illness_indicator, &self.illness_indicator_variants);
        let healthy_hit = probe_any(&self.healthy_indicator, &self.healthy_indicator_variants);
        controls.illness = match (illness_hit.as_ref(), healthy_hit.as_ref()) {
            (Some(hit), None) => {
                controls.infirmary_button =
                    Some((hit.tap_center.0 as i32, hit.tap_center.1 as i32));
                Some(true)
            }
            (None, Some(_)) => Some(false),
            _ => None,
        };
        controls.goal_race = hud.turn.race_day
            || probe_any(&self.goal_race_indicator, &self.goal_race_indicator_variants).is_some();
        for (slot, hit) in [
            (6, probe_any(&self.rest_button, &self.rest_button_variants)),
            (7, self.group_outing_button.as_ref().and_then(probe)),
            (8, probe_any(&self.outing_button, &self.outing_button_variants)),
            (9, probe_any(&self.race_button, &self.race_button_variants)),
        ] {
            if let Some(hit) = hit {
                controls.turn_options.push(TurnOption {
                    train: slot,
                    target: (hit.tap_center.0 as i32, hit.tap_center.1 as i32),
                    visual_score: None,
                    consumes: None,
                });
            }
        }
        controls.trainings = std::array::from_fn(|i| {
            reward(
                &hud.training[i],
                &self.training_badges[i],
                hud.turn.training_failure_pct[i],
                frame,
                mapper,
            )
        });
        controls.race.first_win_missing = uma_vision::race_list_scan::observe_first_win_missing(mapper, boxes);
        controls.goal_fan_urgency = uma_vision::observe_goal_fan_urgency(frame, mapper, boxes);
    }

    pub(super) fn observe_event_choice(
        &self,
        controls: &mut ObservedControls,
        frame: &Frame,
        mapper: &ViewportMapper,
        boxes: &[OcrTextBox],
        confidence: f32,
    ) {
        const EVENT_TITLE_MIN_CONFIDENCE: f32 = 0.75;
        if let Some(title_reg) = self.event_title
            && let Some(rect) = title_reg.pixels(mapper)
        {
            let read_title = |thresh: f32| {
                let mut hits: Vec<_> = boxes.iter().filter(|b| confident_in_rect(b, rect, thresh)).collect();
                hits.sort_by_key(|b| (b.rect_px.y, b.rect_px.x));
                hits.into_iter().map(|b| b.text.trim()).collect::<String>()
            };
            let strict = read_title(confidence);
            let title = if strict.is_empty() { read_title(confidence.min(EVENT_TITLE_MIN_CONFIDENCE)) } else { strict };
            if !title.is_empty() {
                controls.event_title_ocr = Some(title);
            }
            controls.event_owner = boxes.iter().filter(|b| b.rect_px.y < rect.y)
                .find_map(|b| uma_brain::EventOwner::from_page(b.confident_text(confidence)?));
        }
        let hits = uma_vision::probe_slot_grid(frame, mapper, &self.choice_slots, boxes, confidence);
        // Padding needs independent calibration. A missed button never shortens the span.
        let span = self.event_choice_span.clone().or_else(|| {
            (self.choice_slots.len() == 5)
                .then(|| uma_vision::structural_screen::probe_event_choice_span(frame, mapper))
                .flatten()
        });
        let Some(rows) = uma_vision::button_probe::event_choice_rows(&hits, span, boxes, confidence) else {
            return;
        };
        // Only the rank printed on this prompt belongs to its event.
        controls.race.finish_rank = self.event_race_rank.and_then(|r| {
            let rect = r.pixels(mapper)?;
            let mut labels = boxes.iter().filter(|b| b.centered_in(rect));
            let text = labels.next()?.confident_text(confidence)?;
            labels.next().is_none().then_some(())?;
            uma_vision::scene::parse_race_rank(text)
        });
        controls.event_row_count = Some(rows.len());
        for row in rows {
            controls.choice_buttons.push((row.ordinal, row.tap));
            controls.choice_texts.push(row.text);
            if let Some(label) = row.label {
                controls.choice_labels.push((row.ordinal, label));
            }
        }
    }

    pub(super) fn observe_race_result(
        &self,
        controls: &mut ObservedControls,
        frame: &Frame,
        mapper: &ViewportMapper,
        boxes: &[OcrTextBox],
        confidence: f32,
    ) {
        self.race.observe_result(controls, frame, mapper, boxes, confidence);
        if controls.continue_button.is_none()
            && uma_vision::is_race_rank_overlay(mapper, boxes, confidence)
            && let Some(rect) = self.rank_overlay_tap.and_then(|r| r.pixels(mapper))
        {
            controls.continue_button = Some((
                (rect.x + rect.width / 2) as i32,
                (rect.y + rect.height / 2) as i32,
            ));
        }
        // The fans are still being counted and the button is not there yet. A tap on the
        // place badge ends the count, and nothing else lies under it.
        if controls.continue_button.is_none() && controls.race.finish_rank.is_some()
            && let Some(badge) = uma_vision::scene::PLACE_BADGE.pixels(mapper)
        {
            controls.continue_button = Some(((badge.x + badge.width / 2) as i32, (badge.y + badge.height / 2) as i32));
        }
        if let Some(btn_rect) = (uma_vision::AnchoredRegion {
            corners: [0.08, 0.885, 0.49, 0.955],
            zone: uma_core::AnchorZone::Bottom,
        })
        .pixels(mapper)
            && let Some(retry_box) = boxes.iter().find(|b| {
                confident_in_rect(b, btn_rect, confidence)
                    && b.text.trim() == "重新挑战"
                    && uma_vision::is_white_button(frame, b.rect_px)
            })
        {
            let r = retry_box.rect_px;
            controls.alarm_button = Some((
                (r.x + r.width / 2) as i32,
                (r.y + r.height / 2) as i32,
            ));
        }
        // A modal owns the frame, including over a rank, dialogue or retry fallback.
        self.observe_modal(SceneId::RaceResult, controls, frame, mapper, boxes);
    }

    pub(super) fn observe_uncalibrated_scene(
        scene: SceneId,
        controls: &mut ObservedControls,
        frame: &Frame,
        mapper: &ViewportMapper,
        boxes: &[OcrTextBox],
        confidence: f32,
    ) {
        match scene {
            SceneId::CareerPlayback => {
                // Protected text includes takeover/auth and unclassified manual prompts.
                if !uma_vision::structural_screen::has_protected_modal_text(boxes)
                    && uma_vision::structural_screen::classify_modal_ocr(frame, mapper, boxes).is_none()
                {
                    controls.continue_button = uma_vision::probe_in_race_skip_button(frame, mapper, boxes);
                }
            }
            SceneId::RaceEntry => Self::default().observe_race_entry(controls, frame, mapper, boxes, confidence, None),
            SceneId::RaceResult => Self::default().observe_race_result(controls, frame, mapper, boxes, confidence),
            SceneId::AlarmPrompt => Self::default().observe_alarm(controls, frame, mapper, boxes, confidence),
            SceneId::StoryReader => {
                let mut hits = boxes.iter().filter(|b| {
                    (confidence..=1.0).contains(&b.confidence) && matches!(b.text.trim(), "Next" | "下一页" | "次へ")
                });
                if let Some(hit) = hits.next() && hits.next().is_none() {
                    let r = hit.rect_px;
                    controls.continue_button = Some(((r.x + r.width / 2) as i32, (r.y + r.height / 2) as i32));
                }
            }
            SceneId::SkillEvolution => {
                if let Some(evo) = uma_vision::observe_skill_evolution(frame, mapper, boxes) {
                    controls.continue_button = None;
                    controls.skill_evolution = Some(evo);
                }
            }
            SceneId::StartupLogo => {
                controls.continue_button = controls.continue_button
                    .or_else(|| uma_vision::scene::startup_logo_tap(scene, mapper));
            }
            SceneId::Outing => if let Some(hit) = uma_vision::probe_outing_modal(frame, mapper, boxes) {
                controls.continue_button = hit.preferred_tap();
                controls.outing = hit;
            },
            _ => Self::observe_universal_fallback(scene, controls, frame, mapper, boxes),
        }
    }

    pub(super) fn observe_skill_purchase(
        layout: Option<&uma_vision::SkillShopLayout>,
        controls: &mut ObservedControls,
        hud_turn: &mut uma_vision::VisionTurnObservation,
        frame: &Frame,
        mapper: &ViewportMapper,
        boxes: &[OcrTextBox],
        ocr: Option<&uma_vision::OcrEngine>,
    ) {
        let Some(shop) = layout.and_then(|l| uma_vision::observe_skill_shop_with_ocr(frame, mapper, l, boxes, ocr)) else {
            if let Some(cards) = uma_vision::career_end_cards(mapper, boxes) {
                controls.continue_button = Some(cards.finish);
                controls.career_completion = Some(cards.finish);
                controls.dismiss_notice = Some(cards.cancel);
                controls.factor_order = Some(cards.order);
            } else if let Some(page) = uma_vision::factor_order_dialog(frame, mapper, boxes) {
                use uma_vision::FactorOrderPage::{Card, List, NotFixed, Review};
                let cancel = match page {
                    Card { .. } => None,
                    Review { cancel, .. } | List { cancel, .. } | NotFixed { cancel, .. } => Some(cancel),
                };
                (controls.continue_button, controls.career_completion, controls.dismiss_notice) = (cancel, cancel, cancel);
                controls.factor_order = Some(page);
            } else if let (Some((_, y)), Some(_)) = (controls.continue_button, controls.dismiss_notice) {
                if uma_vision::structural_screen::is_career_completion(mapper, boxes)
                    || uma_vision::structural_screen::is_abandon_skills_completion_modal(frame, mapper, boxes)
                {
                    controls.career_completion = controls.continue_button;
                } else {
                    use crate::vision_skill_shop::{SkillModal, observe_skill_modal};
                    controls.skill_modal = observe_skill_modal(mapper, boxes, y).or_else(|| {
                        let index = layout.and_then(|l| l.title_index.as_deref());
                        uma_vision::skill_scan::observe_skill_review(frame, mapper, boxes, ocr, index)
                            .map(SkillModal::Review)
                    });
                }
            }
            return;
        };
        if hud_turn.skill_pt.is_none() {
            hud_turn.skill_pt = shop.skill_pt;
        }
        controls.skill_cart_empty = shop.confirm_tap.is_none()
            && shop.cards.iter().all(|c| c.minus_tap.is_none())
            && layout.is_some_and(|l| uma_vision::skill_scan::empty_skill_cart(frame, mapper, &l.confirm_button));
        controls.skill_shop = Some(shop);
    }

    pub(super) fn observe_factor_result(
        &self,
        controls: &mut ObservedControls,
        frame: &Frame,
        mapper: &ViewportMapper,
        boxes: &[OcrTextBox],
    ) {
        controls.factor_screen = self
            .factor_result
            .as_ref()
            .and_then(|layout| match &self.factor_list {
                Some(list) => uma_vision::factor_scan::observe_factor_result_with_list(frame, mapper, layout, list, boxes),
                None => uma_vision::observe_factor_result(frame, mapper, layout, boxes),
            });
        controls.continue_button = None;
    }
}

#[cfg(test)]
#[path = "rules_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "modal_safety_tests.rs"]
mod modal_safety_tests;
