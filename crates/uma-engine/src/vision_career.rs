//! Pure-vision cross-turn career tracker and turn-bundle assembler (zero fabricated fields).

mod traits;

use serde::{Deserialize, Serialize};
use uma_brain::{RuleTraining, TrainingRestriction};
use uma_core::{ScenarioKind, SceneId, SourceEpoch, UafTurnState};
use uma_vision::{ObservedDeckSlot, ObservedTileDetail};

use crate::ObservedControls;
use crate::vision_assemble::to_rule_training;

mod alarm;
mod diagnostics;
mod lifecycle;
pub(crate) mod checkpoint;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisionParityStatus {
    pub solver_tier: String,
    pub swept_slots: u8,
    pub target_slots: u8,
    pub deck_identified: bool,
    pub tracking_from_turn1: bool,
    #[serde(default)]
    pub missing_fields: Vec<String>,
    pub missing_cards: Vec<uma_brain::uaf_input::MissingCard>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub degradation_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub degradation_detail: Option<String>,
    /// Since when and why the outings with the scenario friend are unsure, while they are missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub friend_lost: Option<crate::vision_uaf_state::FriendLost>,
}

#[derive(Debug, Clone)]
pub(crate) struct VisionTurnBundle {
    pub instance_id: String,
    pub source_epoch: SourceEpoch,
    pub run_id: String,
    pub scenario: ScenarioKind,
    pub turn: u16,
    pub input_rev: u64,
    /// Absolute points derived only from an observed bar and maximum.
    pub lobby_vital: Option<u16>,
    /// Lobby bar percentage in 0..=100, independent of the maximum.
    pub lobby_vital_pct: Option<f32>,
    pub max_vital: Option<u16>,
    pub stats: [Option<u16>; 5],
    // Alternative readings belong only to the current turn and never enter a checkpoint.
    other_stats: [Option<u16>; 5],
    pub(crate) other_gains: [Option<u8>; 5],
    pub caps: [Option<u16>; 5],
    pub mood: Option<u8>,
    pub skill_pt: Option<u32>,
    pub illness: Option<bool>,
    pub is_qie_zhe: Option<bool>,
    pub conditions: Option<crate::vision_uaf_conditions::UafConditions>,
    pub mandatory_race: Option<bool>,
    pub restriction: Option<TrainingRestriction>,
    pub tiles: [Option<ObservedTileDetail>; 5],
    pub(crate) preview_reads: crate::vision_assemble::PreviewReads,
    pub enabled: [Option<bool>; 5],
    pub rule_tiles: [Option<RuleTraining>; 5],
    pub uaf_state: Option<UafTurnState>,
    pub swept_mask: u8,
    /// All selectable trainings, including previews deferred to a later pass.
    pub target_mask: u8,
    /// Only the automatic scan defers unread previews until the others are read.
    pub unread_mask: u8,
    pub sweep_complete: bool,
}

/// These numbers stay fixed while changing pages. Keep a lone different reading
/// off the board. A correction on later pictures replaces it without a new scan.
pub(crate) fn observe_fixed<T: Copy + Eq>(
    current: &mut Option<T>, other: &mut Option<T>, reading: Option<T>,
) -> bool {
    let Some(value) = reading else { return false };
    if current.is_some() && *current != reading && *other != reading {
        *other = Some(value);
        return false;
    }
    *other = None;
    std::mem::replace(current, reading) != reading
}

impl VisionTurnBundle {
    pub(crate) fn has_training_baseline(&self) -> bool {
        self.lobby_vital_pct.is_some() && self.illness.is_some()
    }

    pub fn vital_pct_rounded(&self) -> Option<u16> {
        self.lobby_vital_pct.map(|pct| pct.round() as u16)
    }

    pub(crate) fn clear_sweep(&mut self) {
        self.sweep_complete = false;
        self.swept_mask = 0;
        self.other_gains = [None; 5];
        self.unread_mask = 0;
        self.tiles = Default::default();
        self.preview_reads = Default::default();
        self.rule_tiles = [const { None }; 5];
    }
}

/// Six support cards, the director, the reporter, and Ryoka without her card.
pub(crate) type PartnerBonds = [Option<u8>; 9];

#[derive(Debug, Default)]
pub(crate) struct VisionCareerTracker {
    checkpoint: Option<Box<checkpoint::Store>>,
    trace: Box<diagnostics::Trace>,
    active_run: Option<(SourceEpoch, ScenarioKind, String)>,
    last_scene: SceneId,
    last_turn: u16,
    rewind_streak: Option<(u16, u8)>,
    prep_seen: bool,
    run_completed: bool,
    pub started_from_turn1: bool,
    pub(crate) log: crate::career_report::CareerLog,
    pub(crate) luck: crate::career_report::Luck,
    pub(crate) passive: crate::career_report::Passive,
    pub uma_id: Option<i32>,
    pub prep_legacy_grades: Option<(i32, uma_core::ObservedFullAptitudes)>,
    pub deck_slots: [Option<ObservedDeckSlot>; 6],
    pub deck_vectors: [Option<Vec<f32>>; 6],
    pub permanent_levels: [Option<u8>; 5],
    pub card_bonds: PartnerBonds,
    pub zhong_ma_blue: Option<[i32; 5]>,
    pub max_vital: Option<u16>,
    pub is_qie_zhe: Option<bool>,
    pub partner_vectors: [Option<Vec<f32>>; 6],
    /// Lower bound retained across handoffs. Decisions require the verified accessors.
    pub alarms_used_in_run: u8,
    /// How many of those were the free daily retry.
    pub(crate) free_alarms_in_run: u8,
    alarm_race: Option<alarm::RaceUsage>,
    pending_alarm: Option<String>,
    pub alarm_prompt_consumed: bool,
    alarm_run_verified: bool,
    alarm_race_verified: bool,
    pub alarm_declined_turn: Option<u16>,
    /// The last turn on which a visit to the skill list came to its end.
    pub skill_visit_turn: Option<u16>,
    /// The fans the race list printed last. There are at least as many now.
    pub(crate) known_fans: Option<u32>,
    skill_visit_undated: bool,
    pub uaf: crate::vision_career_uaf::VisionUafState,
    pub bundle: Option<VisionTurnBundle>,
}

pub(crate) fn keep_bonds(bonds: &mut PartnerBonds, tile: &ObservedTileDetail) {
    for part in &tile.partners {
        let Some(pct) = part.bond_pct else { continue };
        if let Some(ds) = part.deck_slot.filter(|&s| s < 6) {
            bonds[ds] = Some(pct);
        } else if let Some(bond) = part.npc_slot.and_then(|n| bonds[6..].get_mut(n)) {
            *bond = Some(pct);
        }
    }
}

impl ObservedControls {
    pub(crate) fn max_vital_reading(&self) -> Option<u16> {
        self.observed_max_vital.or_else(|| self.hud_turn.as_ref()?.observed_max_vital)
    }
}

fn is_prep(scene: SceneId) -> bool {
    matches!(
        scene,
        SceneId::PrepScenario | SceneId::PrepTrainee | SceneId::PrepLegacy
            | SceneId::PrepDeck | SceneId::PrepConfirm | SceneId::StaminaRecovery
    )
}

impl VisionCareerTracker {

    pub(crate) fn owns_run(&self, id: &str) -> bool {
        self.active_run.as_ref().is_some_and(|(_, _, run)| run == id)
    }

    pub fn reset_all(&mut self) {
        self.trace.new_run();
        *self = Self { checkpoint: self.checkpoint.take(), trace: std::mem::take(&mut self.trace), ..Self::default() };
    }

    pub fn note_alarm_declined(&mut self, turn: u16) { self.alarm_declined_turn = Some(turn); }
    /// After a restart on the list itself the turn is only read back in the lobby.
    pub fn end_skill_visit(&mut self, turn: Option<u16>) {
        self.skill_visit_undated = turn.is_none();
        self.skill_visit_turn = turn.or(self.skill_visit_turn);
    }
    pub fn last_skill_visit(&mut self, turn: Option<u16>) -> Option<u16> {
        if self.skill_visit_undated {
            self.end_skill_visit(turn);
        }
        self.skill_visit_turn
    }
    /// Other settings on the turn of the visit are a reason to look at the list again.
    pub fn reopen_skill_visit(&mut self) {
        self.skill_visit_turn = self.skill_visit_turn.filter(|&turn| turn != self.last_turn);
    }
    pub fn is_alarm_declined(&self, turn: u16) -> bool { self.alarm_declined_turn == Some(turn) }

    pub fn invalidate_current_turn_sweep(&mut self) {
        if let Some(b) = &mut self.bundle {
            b.clear_sweep();
            b.input_rev += 1;
        }
    }

    /// New colors or a conflict invalidate both the training previews and the
    /// copy of the board shown to the player before the next reading.
    pub(crate) fn refresh_uaf_board(&mut self) {
        self.invalidate_current_turn_sweep();
        self.uaf.observed_state = self.bundle.as_mut().map(|board| {
            let state = self.uaf.history.to_public_state(board.input_rev);
            board.uaf_state = Some(state.clone());
            state
        });
    }

    pub fn is_pending_rewind(&self) -> bool { self.rewind_streak.is_some() }

    pub(crate) fn note_run_completed(&mut self) {
        if !self.run_completed {
            self.trace_event("career_complete");
        }
        self.run_completed = true;
        self.discard_checkpoint();
    }

    pub(crate) fn observe_frame(
        &mut self,
        instance_id: &str,
        epoch: SourceEpoch,
        run_id: &str,
        scenario: ScenarioKind,
        scene: SceneId,
        controls: &ObservedControls,
    ) -> bool {
        if self.rewind_streak.is_some() {
            return false;
        }
        self.observe_alarm_counts(&controls.alarm);
        self.known_fans = controls.race_list.as_ref().and_then(|list| list.current_fans).or(self.known_fans);
        self.observe_deck(scene, controls);
        self.observe_outing(scene, controls);
        self.observe_trainee(scene, controls);
        let hud_turn = controls.hud_turn.as_ref().and_then(|h| h.turn)
            .filter(|&t| (1..=scenario.max_turn()).contains(&t));
        self.observe_conditions(scene, controls, hud_turn);
        let current = self.bundle.as_ref().filter(|b| {
            b.instance_id == instance_id && b.source_epoch == epoch
                && b.run_id == run_id && b.scenario == scenario
        });
        let swept = scene == SceneId::Training
            && current.is_some_and(|b| b.sweep_complete && hud_turn.is_none_or(|t| t == b.turn));
        if scenario == ScenarioKind::Uaf && current.is_some()
            && matches!(scene, SceneId::UafSportOverview | SceneId::UafConsultation | SceneId::RaceResult)
        {
            return self.finish_frame(scene, controls, false);
        }
        let cached_turn = current.filter(|b| scene == SceneId::Training && (swept || b.lobby_vital_pct.is_some()))
            .map(|b| b.turn);
        let Some(turn) = hud_turn.or(cached_turn) else {
            return false;
        };
        self.log.start(turn);
        if current.is_none_or(|b| b.turn != turn) {
            let mut conditions = None;
            if let Some(prev) = current {
                let (prev_turn, known) = (prev.turn, prev.conditions);
                if scenario == ScenarioKind::Uaf {
                    crate::vision_career_uaf::advance_uaf_turn(self, prev_turn, turn, controls);
                    conditions = known.filter(|_| turn > prev_turn);
                }
            }
            self.bundle = Some(VisionTurnBundle {
                instance_id: instance_id.to_owned(), source_epoch: epoch, run_id: run_id.to_owned(),
                scenario, turn, input_rev: 1, lobby_vital: None, lobby_vital_pct: None, max_vital: None,
                other_stats: [None; 5], other_gains: [None; 5],
                stats: [None; 5], caps: [None; 5], mood: None, skill_pt: None,
                illness: None, is_qie_zhe: None, conditions,
                mandatory_race: None, restriction: None,
                tiles: Default::default(), preview_reads: Default::default(), enabled: [None; 5], rule_tiles: [const { None }; 5],
                uaf_state: None, swept_mask: 0, target_mask: 0b1_1111, unread_mask: 0, sweep_complete: false,
            });
        }
        let mut changed = false;
        {
            let b = self.bundle.as_mut().expect("bundle initialized");
            if let Some(hud) = &controls.hud_turn {
                // A partial first look can cut a digit. Let the first complete line
                // replace it immediately, then keep that baseline while navigating.
                let navigating = matches!(scene, SceneId::CultivationLobby | SceneId::Training)
                    && !b.stats.contains(&None);
                for (i, &val) in hud.five_status.iter().enumerate() {
                    if navigating {
                        changed |= observe_fixed(&mut b.stats[i], &mut b.other_stats[i], val);
                    } else if val.is_some() {
                        b.other_stats[i] = None;
                        changed |= std::mem::replace(&mut b.stats[i], val) != val;
                    }
                }
                if scene != SceneId::Training
                    && let Some(pct) = hud.vital_pct.filter(|p| (0.0..=100.0).contains(p))
                    && b.lobby_vital_pct != Some(pct)
                {
                    b.lobby_vital_pct = Some(pct);
                    changed = true;
                }
                if hud.mood.is_some() && b.mood != hud.mood {
                    b.mood = hud.mood;
                    changed = true;
                }
                if hud.skill_pt.is_some() && b.skill_pt != hud.skill_pt {
                    b.skill_pt = hud.skill_pt;
                    changed = true;
                }
            }
            if let Some(caps) = controls.observed_caps {
                let mapped = caps.map(Some);
                if b.caps != mapped { b.caps = mapped; changed = true; }
                if self.zhong_ma_blue.is_none() && turn < crate::vision_aptitudes::INHERITANCE_TURNS[0] {
                    self.zhong_ma_blue = uma_vision::legacy_factors::stars_from_caps(caps);
                }
            }
            changed |= traits::sync_persisted_traits(
                &mut self.max_vital,
                &mut self.is_qie_zhe,
                b,
                controls,
            );
            // A bar is a percentage. Only convert it after syncing the observed maximum.
            b.lobby_vital = b.lobby_vital_pct.zip(b.max_vital)
                .map(|(pct, max)| (pct * f32::from(max) / 100.0).round() as u16);
            if controls.illness.is_some() && b.illness != controls.illness { b.illness = controls.illness; changed = true; }
            if controls.goal_race && b.mandatory_race != Some(true) {
                b.mandatory_race = Some(true);
                changed = true;
            } else if b.mandatory_race.is_none() && scene == SceneId::CultivationLobby {
                b.mandatory_race = Some(false);
            }
            for (i, rt) in controls.trainings.iter().enumerate() {
                if !swept && let Some(r) = rt
                    && b.rule_tiles[i].as_ref() != Some(r)
                {
                    b.rule_tiles[i] = Some(r.clone());
                    changed = true;
                }
            }
        }
        self.finish_frame(scene, controls, changed)
    }

    fn finish_frame(&mut self, scene: SceneId, controls: &ObservedControls, mut changed: bool) -> bool {
        changed |= self.check_restored_action(controls);
        let b = self.bundle.as_mut().expect("bundle initialized");
        let uaf = b.scenario == ScenarioKind::Uaf;
        if uaf {
            let board = (self.uaf.history.training_colors, b.enabled);
            changed |= crate::vision_career_uaf::merge_uaf_frame(&mut self.uaf.history, b, scene, controls, &self.uaf.evidence);
            if board != (self.uaf.history.training_colors, b.enabled) {
                // Another card or lock. Numbers that are read differently change no choice.
                self.uaf.reading.decided = None;
            }
        }
        changed |= b.update_training_targets(controls);
        if changed { b.input_rev += 1; }
        if uaf {
            b.uaf_state = Some(self.uaf.history.to_public_state(b.input_rev));
            self.uaf.observed_state.clone_from(&b.uaf_state);
        }
        changed
    }

    pub fn record_swept_tile(
        &mut self,
        slot: usize,
        mut detail: ObservedTileDetail,
        rule_fallback: Option<&RuleTraining>,
        refs: crate::PartnerReferences<'_>,
    ) {
        {
            let Some(b) = &mut self.bundle else { return };
            if slot >= 5 {
                return;
            }
            refs.resolve_tile_partners(
                &self.deck_slots, &mut self.partner_vectors, &mut detail,
            );
            if b.swept_mask & (1 << slot) != 0 && b.tiles[slot].as_ref() == Some(&detail) {
                return;
            }
            let is_camp = (37..=40).contains(&b.turn)
                || (61..=64).contains(&b.turn);
            if !is_camp && detail.facility_level.is_some() {
                self.permanent_levels[slot] = detail.facility_level;
            }
            keep_bonds(&mut self.card_bonds, &detail);
            let derived_rule = to_rule_training(&detail).or_else(|| rule_fallback.cloned());
            if let Some(r) = derived_rule {
                b.rule_tiles[slot] = Some(r);
            }
            b.enabled[slot] = Some(true);
            b.tiles[slot] = Some(detail);
            b.unread_mask &= !(1 << slot);
            b.swept_mask |= 1 << slot;
            b.sweep_complete = (b.swept_mask & b.target_mask) == b.target_mask;
            b.input_rev += 1;
        }
    }
}


#[cfg(test)]
#[path = "vision_career_regression.rs"]
mod regression;

#[cfg(test)]
#[path = "../tests/p1c/career.rs"]
mod p1c;
