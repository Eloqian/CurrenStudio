//! Frame-local race evidence. All optional regions come from the scene calibration.
use super::*;
use uma_vision::race_list_scan::{RaceConfirmLayout, RaceConfirmModal, RaceDetailsLayout};

#[derive(Clone, Default)]
pub struct RaceEvidence {
    /// Finishes a goal still lacks and the place they need, from the notice of the game.
    pub goal_places_missing: Option<(u8, u8)>,
    pub first_win_missing: Option<bool>,
    pub finish_rank: Option<u8>,
    pub confirmation: Option<(u64, RaceConfirmModal)>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct RaceCalibration {
    pub details: RaceDetailsLayout,
    pub confirmations: Vec<RaceConfirmLayout>,
    /// Front, Pace, Late, End.
    pub picker_markers: Option<[ColorMarker; 4]>,
    /// Runaway, Front, Pace, Late, End.
    pub picker_markers_5: Option<[ColorMarker; 5]>,
}

impl RaceCalibration {
    pub(super) fn observe_result(
        &self,
        controls: &mut ObservedControls,
        frame: &Frame,
        mapper: &ViewportMapper,
        boxes: &[OcrTextBox],
        confidence: f32,
    ) {
        controls.race.finish_rank = uma_vision::scene::observe_race_rank(mapper, boxes, confidence)
            .or_else(|| uma_vision::scene::observe_settled_rank(frame, mapper, boxes, confidence));
    }
}

impl RuleControlLayout {
    pub(in crate::runtime_observer) fn observe_race_entry(
        &self,
        controls: &mut ObservedControls,
        frame: &Frame,
        mapper: &ViewportMapper,
        boxes: &[OcrTextBox],
        confidence: f32,
        ocr: Option<&uma_vision::OcrEngine>,
    ) {
        // Generic navigation labels in the legacy layout carry no price evidence.
        // A paid indicator can veto a free reading, but cannot authorize a spend.
        let mut free = false;
        let paid_indicator = self
            .paid_race_indicators
            .iter()
            .any(|spec| uma_vision::probe_button(frame, mapper, spec, boxes, confidence).is_some());
        let mut conflict = paid_indicator;
        for b in boxes {
            let label = b.text.trim();
            if matches!(
                label,
                "免费参赛"
                    | "免费参加比赛"
                    | "参赛免费"
                    | "参赛费免费"
                    | "参赛费0"
                    | "参赛费：0"
                    | "参赛费:0"
                    | "参赛费用0"
                    | "报名费0"
            ) {
                free |= b.confident_text(confidence).is_some();
            } else if [
                "参赛费",
                "报名费",
                "消耗",
                "萝卜",
                "宝石",
                "金币",
                "马尼",
                "训练值",
                "TP",
                "tp",
                "付费",
                "用完",
            ]
            .iter()
            .any(|token| label.contains(token))
            {
                conflict = true;
            }
        }
        if let Some(modal) = uma_vision::race_list_scan::observe_race_confirm(
            frame,
            mapper,
            boxes,
            &self.race.confirmations,
        ) {
            controls.paid_race = (paid_indicator || modal.premium_currency).then_some(true);
            controls.race.confirmation = Some((frame.frame_id, modal));
            controls.continue_button = None;
            controls.dismiss_notice = None;
            return;
        }
        controls.race_list = uma_vision::observe_race_list(frame, mapper, boxes);
        // Career 赛事一览 displays no explicit "免费参赛" label; a positively parsed
        // career race list with a green 参赛 button and zero paid indicators is free.
        let career_list_free = controls
            .race_list
            .as_ref()
            .is_some_and(|list| list.enter_button.is_some() && !list.cards.is_empty());
        controls.paid_race = ((free || career_list_free) && !conflict).then_some(false);
        controls.race.first_win_missing = uma_vision::race_list_scan::observe_first_win_missing(mapper, boxes);
        if let Some(list) = controls.race_list.as_mut() {
            self.race
                .details
                .bind_cards(list, mapper, boxes, confidence);
        }
        controls.paddock = uma_vision::paddock_style::observe_paddock_with_calibration(
            frame,
            mapper,
            boxes,
            ocr,
            self.race.picker_markers.as_ref(),
            self.race.picker_markers_5.as_ref(),
        );
        if let Some(uma_vision::ObservedPaddock::PaddockView { .. }) = controls.paddock {
            controls.continue_button = None;
            if !conflict && controls.race_list.is_none() {
                controls.paddock_navigation =
                    PaddockNavigation::observe(frame, mapper, boxes, confidence);
            }
        }
    }
}
