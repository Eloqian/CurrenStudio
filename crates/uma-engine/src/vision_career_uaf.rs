//! Pure-vision U.A.F. integration glue for `VisionCareerTracker` and `DefaultFrameObserver`.

use uma_brain::TrainingRestriction;
use uma_core::{
    ActionIntent, Frame, ScenarioKind, SceneId, UafSportColor, ViewportMapper,
};
use uma_vision::{OcrTextBox, UafLexicon, UafRoiLayout};

use crate::ObservedControls;
use crate::scenarios::uaf::{PICK_FRIEND, PICK_GUEST, PICK_TRAINEE, UafObservation};
use crate::vision_career::{VisionCareerTracker, VisionTurnBundle};
use crate::vision_sweep::{SweepAction, VisionTrainingSweeper};
use crate::vision_uaf_state::{PendingUafAction, PendingUafActionKind, VisionUafHistory};

#[derive(Debug, Default)]
pub(crate) struct VisionUafState {
    pub(crate) reading: crate::vision_uaf_reading::UafReading,
    pub history: VisionUafHistory,
    /// See `check_restored_action`.
    pub before_restored_action: Option<Box<VisionUafHistory>>,
    /// The choice that was sent before the player could act as well. It counts for the next
    /// turn only while the totals agree.
    pub doubted_action: Option<PendingUafAction>,
    pub evidence: crate::vision_uaf_state::TurnEvidence,
    pub overview_peek_active: bool,
    /// Since when the overview has been on screen.
    pub overview_seen_ms: Option<u64>,
    pub conditions: crate::vision_uaf_conditions::ConditionScan,
    pub event_text: crate::vision_uaf_announce::EventText,
    pub deck_attempts: u8,
    /// The game itself has shown the deck since the start.
    pub deck_seen: bool,
    /// The game showed somebody who does not belong to the career on record.
    pub career_doubted: bool,
    /// Who an event has shown instead of the trainee on record.
    pub other_trainee: Option<i32>,
    /// The sport levels of a record that is more than one turn old, until the overview is seen.
    pub levels_before_gap: Option<[Option<u8>; 15]>,
    /// The trainings of this turn were read with another deck, or with none.
    pub deck_changed: bool,
    pub outing: crate::vision_uaf_outing::OutingPeek,
    /// Our menu has not led to the formation page yet.
    pub deck_menu_open: bool,
    pub observed_state: Option<uma_core::UafTurnState>,
}

impl VisionCareerTracker {
    /// A turn nobody watched leaves its mark on the trainings of the next one.
    pub(crate) fn read_previous_turn(&mut self, db: Option<&uma_brain::CardDatabase>) {
        // A partial preview can already name a partner, but others may still appear.
        if let Some(b) = &self.bundle && b.swept_mask & b.target_mask == b.target_mask {
            let types = crate::vision_uaf_state::card_types(&self.deck_slots, db);
            self.uaf.history.read_previous_action(b.turn, &b.tiles, &types);
        }
    }

    pub(crate) fn on_uaf_handoff(&mut self, consultation_pending: bool) {
        self.uaf.reading = Default::default();
        self.uaf.overview_seen_ms = None;
        if let Some(b) = &mut self.bundle {
            (b.unread_mask, b.preview_reads) = (0, Default::default());
        }
        let history = &mut self.uaf.history;
        if let Some(sent) = history.pending_action.as_ref().filter(|a| !a.kind.is_committed()) {
            self.uaf.doubted_action = Some(sent.clone());
        }
        if consultation_pending {
            // A manual swap may change both the board and remaining uses during handoff.
            history.training_colors = [None; 5];
            history.tile_level_gains = [None; 5];
            history.consultations_remaining = None;
            self.uaf.observed_state = None;
            if let Some(b) = &mut self.bundle {
                b.uaf_state = None;
            }
            self.invalidate_current_turn_sweep();
        }
    }
}

/// Populate `controls.uaf` (and derive training restriction when padlocks match positively).
#[allow(clippy::too_many_arguments)]
pub(crate) fn observe_uaf_controls(
    scene: SceneId,
    frame: &Frame,
    mapper: &ViewportMapper,
    layout: &UafRoiLayout,
    lexicon: Option<&UafLexicon>,
    boxes: &[OcrTextBox],
    confidence: f32,
    ocr: Option<&uma_vision::OcrEngine>,
    controls: &mut ObservedControls,
) {
    let mut uaf = UafObservation::default();
    match scene {
        SceneId::CultivationLobby => {
            let obs = uma_vision::observe_uaf_lobby(frame, mapper, layout, boxes, confidence);
            uaf.tournament_open = obs.tournament_open_button;
            uaf.lobby = Some(obs);
        }
        SceneId::Training => {
            let obs = uma_vision::observe_uaf_training(frame, mapper, layout, boxes, confidence, ocr);
            let locked_cnt = obs.tile_locked.iter().filter(|&&v| v == Some(true)).count();
            let unlocked: Vec<usize> = obs
                .tile_locked
                .iter()
                .enumerate()
                .filter_map(|(i, &v)| (v == Some(false)).then_some(i))
                .collect();
            if locked_cnt == 4 && unlocked.len() == 1 {
                controls.restriction = Some(TrainingRestriction::Only(unlocked[0] as u8));
            } else if locked_cnt == 0 && unlocked.len() == 5 && controls.restriction.is_none() {
                controls.restriction = Some(TrainingRestriction::Unrestricted);
            } else if locked_cnt == 5 || (locked_cnt > 0 && unlocked.len() > 1 && locked_cnt + unlocked.len() == 5) {
                controls.restriction_conflict = true;
            }
            uaf.training = Some(obs);
        }
        SceneId::UafConsultation => {
            uaf.consultation = Some(uma_vision::observe_uaf_consultation(
                frame, mapper, layout, lexicon, boxes, confidence,
            ));
        }
        SceneId::UafSportOverview => {
            uaf.overview = Some(uma_vision::uaf_vision::observe_uaf_sport_overview_with_ocr(
                frame, mapper, layout, lexicon, boxes, confidence, ocr,
            ));
        }
        SceneId::RaceResult => {
            let obs = uma_vision::observe_uaf_tournament_result(frame, mapper, layout, lexicon, boxes, confidence);
            if obs.visible {
                uaf.tournament_result = Some(obs);
            } else {
                uaf.race_rank_visible = uma_vision::is_race_rank_overlay(mapper, boxes, confidence);
            }
        }
        SceneId::SystemModal => {
            use uma_vision::UafPrompt;
            match lexicon.and_then(|l| uma_vision::observe_uaf_prompt(frame, mapper, layout, l, boxes, confidence)) {
                Some(UafPrompt::Opening(pt)) => uaf.tournament_open = pt,
                Some(UafPrompt::Concert(pt)) => uaf.concert_skip = pt,
                Some(UafPrompt::TournamentCutin(pt)) => uaf.tournament_skip = Some(pt),
                Some(UafPrompt::HeatCutin) | None => {}
            }
        }
        _ => {}
    }
    controls.uaf = uaf;
}

pub(crate) fn merge_uaf_frame(
    hist: &mut VisionUafHistory,
    b: &mut VisionTurnBundle,
    scene: SceneId,
    controls: &ObservedControls,
    evidence: &crate::vision_uaf_state::TurnEvidence,
) -> bool {
    let turn = b.turn;
    let mut changed = false;
    // An adjacent HUD turn is processed before this merge. Seeing the same
    // turn's action board again means the outing or race was cancelled or rejected.
    // Going out alone starts from the lobby itself, which stays in sight for a moment.
    if matches!(scene, SceneId::CultivationLobby | SceneId::Training)
        && matches!(hist.pending_action.as_ref().map(|p| &p.kind),
            Some(PendingUafActionKind::Outing { is_friend: None | Some(true) } | PendingUafActionKind::OutingWithSomeone
                | PendingUafActionKind::RegisteredRace))
    {
        hist.pending_action = None;
    }
    match scene {
        SceneId::CultivationLobby => {
            if let Some(l) = &controls.uaf.lobby {
                changed |= hist.apply_color_totals(turn, l.color_totals);
                changed |= hist.reconcile_levels(turn, evidence);
                changed |= hist.sync_heat_and_buff(l.heat_active, l.heat_charges);
                if l.friend_badge.is_some() && hist.friend_badge != l.friend_badge {
                    hist.friend_badge = l.friend_badge;
                    hist.friend_badge_seen |= l.friend_badge == Some(true);
                    changed = true;
                }
                if l.consultations_remaining.is_some()
                    && hist.consultations_remaining != l.consultations_remaining
                {
                    hist.consultations_remaining = l.consultations_remaining;
                    changed = true;
                }
            }
        }
        SceneId::Training => {
            if let Some(t) = &controls.uaf.training {
                changed |= hist.apply_color_totals(turn, t.color_totals);
                changed |= hist.reconcile_levels(turn, evidence);
                changed |= hist.sync_heat_and_buff(t.heat_active, t.heat_charges);
                // A lower count over the very same cards can be a misread.
                let left = t.consultations_remaining.or(hist.consultations_remaining);
                let fewer = hist.training_colors.iter().any(Option::is_some)
                    && left.zip(hist.cards_left).is_some_and(|(now, before)| now < before);
                let same_cards = !t.training_colors.contains(&None) && t.training_colors == hist.training_colors;
                let whole = t.consultations_remaining.is_some();
                if (fewer && !same_cards) || (whole && hist.shows_color_swap(t)) {
                    b.clear_sweep();
                    (hist.training_colors, hist.tile_level_gains) = (t.training_colors, [None; 5]);
                    changed = true;
                }
                if t.consultations_remaining.is_some() && !(fewer && same_cards) {
                    changed |= hist.consultations_remaining != t.consultations_remaining;
                    hist.consultations_remaining = t.consultations_remaining;
                }
                hist.cards_left = hist.consultations_remaining;
                for i in 0..5 {
                    let clear = whole && t.tile_sport_levels[i].is_some();
                    if let Some(col) = t.training_colors[i]
                        && hist.training_colors[i].is_none_or(|known| clear && known != col)
                    {
                        hist.training_colors[i] = Some(col);
                        changed = true;
                    }
                    if let Some(locked) = t.tile_locked[i]
                        && b.enabled[i].is_none_or(|known| whole && known == locked)
                    {
                        b.enabled[i] = Some(!locked);
                        changed = true;
                    }
                }
                let mut active_levels = [None; 15];
                for i in 0..5 {
                    changed |= crate::vision_career::observe_fixed(
                        &mut hist.tile_level_gains[i], &mut b.other_gains[i], t.tile_level_gains[i],
                    );
                    if let (Some(col), Some(lv)) = (hist.training_colors[i], t.tile_sport_levels[i]) {
                        active_levels[col.index() * 5 + i] = Some(lv);
                    }
                }
                changed |= hist.apply_sport_levels(turn, active_levels, false);
                // The cards can have supplied what the totals still lacked.
                changed |= hist.reconcile_levels(turn, evidence);
            }
        }
        // Modal counts and previews belong exclusively to the verified swap receipt.
        SceneId::UafSportOverview => {
            if controls.uaf.overview.as_ref().is_some_and(|ov| ov.visible) {
                changed |= hist.apply_color_totals(turn, evidence.totals);
                changed |= hist.reconcile_levels(turn, evidence);
            }
        }
        SceneId::RaceResult => {
            if let Some(res) = &controls.uaf.tournament_result
                && res.visible
            {
                changed |= hist.record_tournament_result(turn, res);
            } else if controls.uaf.race_rank_visible || controls.race.finish_rank.is_some() {
                // RaceResult also covers cutscenes. Only the observed rank proves a race.
                hist.pending_action = Some(PendingUafAction { turn1: turn, kind: PendingUafActionKind::ObservedRace });
            }
        }
        _ => {}
    }
    changed
}

pub(crate) fn advance_uaf_turn(
    tracker: &mut VisionCareerTracker,
    prev_turn: u16,
    new_turn: u16,
    controls: &ObservedControls,
) {
    tracker.uaf.overview_peek_active = false;
    let unproven = 1 < prev_turn && prev_turn < new_turn && tracker.friend_unproven(prev_turn);
    if let Some(before) = tracker.uaf.before_restored_action.take().filter(|_| unproven) {
        tracker.uaf.history.take_back_friend(*before, prev_turn - 1);
    }
    tracker.uaf.evidence = Default::default();
    let doubted = tracker.uaf.doubted_action.take();
    if doubted.is_some_and(|sent| new_turn == prev_turn + 1 && tracker.uaf.history.pending_action.as_ref() == Some(&sent)) {
        tracker.uaf.before_restored_action =
            Some(Box::new(VisionUafHistory { pending_action: None, ..tracker.uaf.history.clone() }));
    }
    if new_turn == prev_turn + 1 {
        tracker.suppose_who_came_along();
    }
    let stats = controls.hud_turn.as_ref().map_or([None; 5], |h| h.five_status);
    let history = &mut tracker.uaf.history;
    // A visit can be cancelled. Without a result panel, illness must visibly clear on the next date.
    if matches!(history.pending_action.as_ref().map(|p| &p.kind), Some(PendingUafActionKind::Infirmary))
        && controls.illness != Some(false)
    {
        history.pending_action = None;
    }
    tracker.luck.advance(prev_turn, new_turn, history);
    history.on_turn_advance(prev_turn, new_turn, stats);
    if history.friend_stage == Some(2) && history.friend_badge == Some(false) {
        // Every outing is used. The lobby of a summer camp cannot show it again.
        history.friend_outings_used = history.friend_outings_used.or(Some(5));
    }
    (history.friend_badge, history.friend_unlisted) = (None, false);
    if history.friend_stage.is_none()
        && let Some(slot) = crate::vision_uaf_state::friend_slot(&tracker.deck_slots)
    {
        // The unproven turn may have raised it.
        let bond = tracker.card_bonds[slot].take();
        history.doubt.bond = bond.or(history.doubt.bond);
    }
}

/// A page whose numbers stay unread this long is closed as it is.
const OVERVIEW_READ_MS: u64 = 2_000;

/// All levels are read, and those of each colour add up to its printed total.
pub(crate) fn overview_complete(ov: &uma_vision::UafSportOverviewObservation) -> bool {
    (0..3).all(|c| {
        let levels = ov.sport_levels[c * 5..][..5].iter().map(|lv| lv.map(u16::from));
        ov.color_totals[c].is_some() && levels.sum::<Option<u16>>() == ov.color_totals[c]
    })
}

pub(crate) fn drive_uaf_overview_peek(
    scene: SceneId,
    controls: &ObservedControls,
    tracker: &mut VisionCareerTracker,
    sweeper: &mut VisionTrainingSweeper,
    now_ms: u64,
) -> Option<SweepAction> {
    let b = tracker.bundle.as_ref()?;
    if b.scenario != ScenarioKind::Uaf {
        return None;
    }
    let turn = b.turn;
    if scene != SceneId::UafSportOverview {
        tracker.uaf.overview_seen_ms = None;
    }
    let should_reset = !b.sweep_complete && b.swept_mask == 0;
    if scene == SceneId::UafSportOverview && tracker.uaf.overview_peek_active {
        if should_reset { sweeper.reset(); }
        if let Some(ov) = &controls.uaf.overview
            && ov.visible
        {
            // The page opens under a flash that hides some numbers.
            let since = *tracker.uaf.overview_seen_ms.get_or_insert(now_ms);
            let history = &tracker.uaf.history;
            let resolved = history.levels_settled(turn) && !history.results_pending(turn);
            if !resolved && !overview_complete(ov) && (now_ms.saturating_sub(since) < OVERVIEW_READ_MS
                || tracker.requested_pages().needs_overview())
            {
                return Some(SweepAction::Wait("await complete uaf sport overview"));
            }
            tracker.uaf.history.mark_peek_attempted(turn);
            if let Some((x, y)) = ov.close_button.or(controls.dismiss_notice) {
                return Some(SweepAction::Tap(ActionIntent::Tap {
                    x, y, reason: "close peeked uaf sport overview".into(),
                }));
            }
        }
        return Some(SweepAction::Wait("await peeked uaf sport overview"));
    }
    if scene == SceneId::CultivationLobby
        && tracker.uaf.history.needs_overview_peek(turn)
        && !(b.pending_previews() != 0 && tracker.uaf.history.levels_proved
            && !tracker.uaf.history.level_drift_dirty && tracker.uaf.evidence.totals.contains(&None)
            && !tracker.requested_pages().needs_overview())
        && let Some((x, y)) = controls.uaf.lobby.as_ref().and_then(|l| l.sport_overview_button)
    {
        if should_reset { sweeper.reset(); }
        return Some(SweepAction::Tap(ActionIntent::Tap {
            x, y, reason: "peek uaf sport overview".into(),
        }));
    }
    None
}

pub(crate) fn note_uaf_dispatched(
    tracker: &mut VisionCareerTracker,
    turn: u16,
    intent: &ActionIntent,
    turn_options: &[crate::flow::TurnOption],
) {
    let Some(b) = tracker.bundle.as_ref().filter(|b| b.scenario == ScenarioKind::Uaf && b.turn == turn) else {
        return;
    };
    let illness = b.illness;
    let trainings: [_; 5] = std::array::from_fn(|slot| tracker.training_kind(slot as u8));
    let history = &mut tracker.uaf.history;
    let mut record_slot = |slot: u8| {
        let kind = match slot {
            0..=4 => trainings[usize::from(slot)].clone().expect("bound training board"),
            6 => PendingUafActionKind::Rest,
            7 | 8 => PendingUafActionKind::Outing { is_friend: history.outing_without_picker(&tracker.deck_slots) },
            // Race entry is cancellable until its registration is confirmed.
            9 => {
                history.pending_action = None;
                return;
            }
            _ => return,
        };
        history.pending_action = Some(PendingUafAction { turn1: turn, kind });
    };
    if matches!(intent, ActionIntent::Tap { reason, .. } if reason == crate::vision_uaf_conditions::OPEN) {
        tracker.note_conditions_opened(turn);
        return;
    }
    if matches!(intent, ActionIntent::Tap { reason, .. } if reason == crate::vision_uaf_outing::OPEN) {
        tracker.note_outing_peek(turn);
        return;
    }
    match intent {
        ActionIntent::Tap { x, y, reason } => match reason.as_str() {
            crate::vision_uaf_deck::OPEN_MENU => {
                tracker.uaf.deck_attempts += 1;
                tracker.uaf.deck_menu_open = true;
            }
            crate::vision_uaf_deck::OPEN_FORMATION => tracker.uaf.deck_menu_open = false,
            "peek uaf sport overview" => tracker.uaf.overview_peek_active = true,
            "close peeked uaf sport overview" => tracker.uaf.overview_peek_active = false,
            PICK_FRIEND | PICK_GUEST | PICK_TRAINEE => {
                let with = |friend| PendingUafActionKind::Outing { is_friend: Some(friend) };
                let kind = match reason.as_str() {
                    PICK_TRAINEE => with(false),
                    PICK_GUEST if history.friend_stays_home(&tracker.deck_slots) => with(false),
                    PICK_GUEST => PendingUafActionKind::OutingWithSomeone,
                    _ if history.friend_outings_used == Some(5) => PendingUafActionKind::Outing { is_friend: None },
                    _ => with(true),
                };
                history.pending_action = Some(PendingUafAction { turn1: turn, kind });
            }
            crate::vision_race::CONFIRM_REGISTRATION => {
                history.pending_action = Some(PendingUafAction {
                    turn1: turn,
                    kind: PendingUafActionKind::RegisteredRace,
                });
            }
            "visit infirmary" if illness == Some(true) => {
                history.pending_action = Some(PendingUafAction {
                    turn1: turn,
                    kind: PendingUafActionKind::Infirmary,
                });
            }
            "select turn option" => {
                tracker.uaf.outing.open = false;
                if let Some(opt) = turn_options.iter().find(|o| o.target == (*x, *y))
                    && let Ok(slot) = u8::try_from(opt.train)
                    && matches!(slot, 6..=9)
                {
                    record_slot(slot);
                }
            }
            _ => {}
        },
        ActionIntent::ConsumableTap {
            consumable: uma_core::ConsumableKind::CommitTraining,
            action_key,
            ..
        } => {
            if let Some(slot) = action_key.rsplit_once("-action-").and_then(|(_, s)| s.parse::<u8>().ok()) {
                record_slot(slot);
            }
        }
        _ => {}
    }
}

pub(crate) fn on_consult_reconciled(
    tracker: &mut VisionCareerTracker,
    sweeper: &mut VisionTrainingSweeper,
    controls: &ObservedControls,
    action_key: &str,
) -> (Option<u8>, Option<[UafSportColor; 5]>) {
    let Some((rem, colors)) = controls.uaf.consultation_result(action_key) else {
        return (None, None);
    };
    // An earlier picture may have counted this swap already. The key holds the count before it.
    let rem = rem.or_else(|| crate::scenarios::uaf::parse_uaf_consult_key(action_key)?.2.checked_sub(1));
    (tracker.uaf.history.consultations_remaining, tracker.uaf.history.cards_left) = (rem, rem);
    tracker.uaf.history.training_colors = colors.map(Some);
    tracker.uaf.history.tile_level_gains = [None; 5];
    tracker.uaf.history.consulted_steps_this_turn =
        tracker.uaf.history.consulted_steps_this_turn.saturating_add(1);
    tracker.refresh_uaf_board();
    sweeper.reset();
    (rem, Some(colors))
}

pub(crate) fn deck_has_ryoka(deck_slots: &[Option<uma_vision::ObservedDeckSlot>; 6]) -> Option<bool> {
    let ids = deck_slots.each_ref().map(|s| s.as_ref().and_then(|d| d.card_id));
    if ids.iter().any(|id| matches!(id, Some(30188 | 10104))) {
        Some(true)
    } else if ids.iter().all(Option::is_some) {
        Some(false)
    } else {
        None
    }
}

#[path = "vision_uaf_static.rs"]
mod features;
pub(crate) use features::{UafProfile, apply_uaf_static_fields};

#[cfg(test)]
#[path = "vision_career_uaf_tests.rs"]
mod tests;
