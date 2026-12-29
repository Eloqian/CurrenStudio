//! Versioned passive evidence. Never serialize runtime IDs, executable actions,
//! solver requests, live vectors or a training sweep.
use super::super::{VisionCareerTracker, alarm::RaceUsage};
use crate::vision_aptitudes::AptitudeTracker;
use crate::vision_uaf_state::{PendingUafAction, PendingUafActionKind, TurnEvidence, VisionUafHistory};
use crate::{ObservedControls, VerifiedDeck};
use serde::{Deserialize, Serialize};
use uma_core::{AptitudeProvenance, ObservedFullAptitudes, ScenarioKind, SceneId, SnapshotIdentity};
use uma_vision::ObservedDeckSlot;

const VERSION: u8 = 1;

/// These observations require a fresh committed identity before they can be used.
pub(crate) struct Restored {
    pub(crate) grades: Option<Grades>,
    pub(crate) uaf_finish: Option<crate::vision_uaf_state::UafRaceResult>,
    pub(crate) entered_race: Option<EnteredRace>,
}

/// Catalog number and printed grade of the race this turn belongs to.
type EnteredRace = (u32, Option<uma_vision::ObservedRaceGrade>);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct DeckSlot {
    slot: usize,
    card_id: Option<u32>,
    limit_break: Option<u8>,
}

impl DeckSlot {
    fn observed(self) -> ObservedDeckSlot {
        ObservedDeckSlot {
            slot: self.slot,
            card_id: self.card_id,
            limit_break: self.limit_break,
            live_vector: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Grades {
    turn: u16,
    provenance: AptitudeProvenance,
    grades: ObservedFullAptitudes,
}

impl Grades {
    fn valid(&self, turn: u16) -> bool {
        self.turn <= turn
            && matches!(
                self.provenance,
                AptitudeProvenance::VisualPrepConfirm | AptitudeProvenance::VisualStatusPanel
            )
            && self.grades != ObservedFullAptitudes::default()
            && self
                .grades
                .surface
                .iter()
                .chain(&self.grades.distance)
                .chain(&self.grades.strategy)
                .flatten()
                .all(|&g| g <= 7)
    }

    pub(crate) fn rebind(
        self,
        tracker: &mut AptitudeTracker,
        id: &SnapshotIdentity,
        trainee: Option<i32>,
    ) {
        tracker.record_visual(
            id,
            self.turn,
            trainee.map(|v| v as u32),
            self.provenance,
            self.grades,
        );
    }
}

/// Other releases add and drop fields. Reject a file without the essentials.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct VisionCareerCheckpoint {
    version: u8,
    scenario: ScenarioKind,
    pub instance_id: String,
    pub uma_id: Option<i32>,
    deck_slots: [Option<DeckSlot>; 6],
    pub last_turn: u16,
    started_from_turn1: bool,
    pub(super) log: crate::career_report::CareerLog,
    prep_seen: bool,
    alarm_run_verified: bool,
    alarm_race_verified: bool,
    alarms_used_in_run: u8,
    free_alarms_in_run: u8,
    alarm_race: Option<RaceUsage>,
    alarm_declined_turn: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    entered_race: Option<EnteredRace>,
    skill_visit_turn: Option<u16>,
    // Keep the eight-slot array readable by earlier releases.
    card_bonds: [Option<u8>; 8],
    #[serde(skip_serializing_if = "Option::is_none")]
    ryoka_npc_bond: Option<u8>,
    permanent_levels: [Option<u8>; 5],
    max_vital: Option<u16>,
    is_qie_zhe: Option<bool>,
    zhong_ma_blue: Option<[i32; 5]>,
    hud_stats: [Option<u16>; 5],
    uaf_history: VisionUafHistory,
    /// The formation may be confirmed before the first overview after a gap.
    #[serde(skip_serializing_if = "Option::is_none")]
    levels_before_gap: Option<[Option<u8>; 15]>,
    /// The history before the action that no total of this turn has confirmed yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    before_action: Option<Box<VisionUafHistory>>,
    /// What this turn has shown about that action so far.
    #[serde(skip_serializing_if = "Option::is_none")]
    action_evidence: Option<TurnEvidence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) uaf_finish: Option<crate::vision_uaf_state::UafRaceResult>,
    aptitudes: Option<Grades>,
}

impl VisionCareerCheckpoint {
    pub(super) fn matches_instance(&self, instance: &str) -> bool {
        self.instance_id.is_empty() || self.instance_id == instance
    }

    /// What was actually compared, before the first frame can replace the file.
    pub(super) fn evidence(&self, instance: &str, controls: &ObservedControls) -> serde_json::Value {
        let index = |name: &str| name.strip_prefix("mumu-")?.parse::<u32>().ok();
        if !self.matches_instance(instance) {
            // Do not include a different instance's characters or formation.
            return serde_json::json!({
                "saved_instance": index(&self.instance_id), "observed_instance": index(instance),
                "saved_turn": self.last_turn, "turn": controls.hud_turn.as_ref().and_then(|h| h.turn),
            });
        }
        serde_json::json!({
            "saved_instance": index(&self.instance_id), "observed_instance": index(instance),
            "saved_turn": self.last_turn, "saved_stats": self.hud_stats,
            "saved_tracking_from_turn1": self.started_from_turn1,
            "saved_blue_factors": self.zhong_ma_blue,
            "saved_friend_stage": self.uaf_history.friend_stage,
            "saved_outings_used": self.uaf_history.friend_outings_used,
            "saved_trainee_id": self.uma_id, "observed_trainee_id": controls.observed_uma_id,
            "saved_card_ids": self.deck_slots.map(|s| s.and_then(|s| s.card_id)),
            "observed_card_ids": controls.deck_slots.as_ref().map(|d| d.each_ref().map(|s| s.card_id)),
            "turn": controls.hud_turn.as_ref().and_then(|h| h.turn),
            "observed_stats": controls.hud_turn.as_ref().map(|h| h.five_status),
        })
    }

    pub(super) fn card_id(&self, slot: usize) -> Option<u32> {
        self.deck_slots.get(slot)?.as_ref()?.card_id
    }

    fn complete_deck(&self) -> Option<VerifiedDeck> {
        let [Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)] = self.deck_slots else {
            return None;
        };
        VerifiedDeck::from_slots(&[a, b, c, d, e, f].map(DeckSlot::observed))
    }

    pub(super) fn capture(
        v: &VisionCareerTracker,
        game: &crate::CommittedSnapshot,
        aptitudes: &AptitudeTracker,
        race: &crate::vision_race::VisionRaceController,
    ) -> Self {
        let identity = &game.identity;
        let deck_slots = v.deck_slots.each_ref().map(|slot| {
            slot.as_ref().map(|s| DeckSlot {
                slot: s.slot,
                card_id: s.card_id,
                limit_break: s.limit_break,
            })
        });
        let same_bundle = v.bundle.as_ref().filter(|b| b.turn == v.last_turn);
        let validity = game.validity.filter(|_| game.turn == v.last_turn);
        let hud_stats = std::array::from_fn(|i| {
            same_bundle.and_then(|b| b.stats[i]).or_else(|| {
                validity
                    .is_some_and(|val| val.five_status[i])
                    .then_some(game.five_status[i])
            })
        });
        Self {
            version: VERSION,
            scenario: game.scenario,
            instance_id: identity.instance_id.clone(),
            uma_id: v.uma_id,
            deck_slots,
            last_turn: v.last_turn,
            started_from_turn1: v.started_from_turn1,
            log: v.log.clone(),
            prep_seen: v.prep_seen,
            alarm_run_verified: v.alarm_run_verified,
            alarm_race_verified: v.alarm_race_verified,
            alarms_used_in_run: v.alarms_used_in_run,
            free_alarms_in_run: v.free_alarms_in_run,
            alarm_race: v.alarm_race.filter(|race| race.turn == v.last_turn),
            alarm_declined_turn: v.alarm_declined_turn.filter(|&turn| turn == v.last_turn),
            entered_race: race.active_entered_race(game).filter(|_| game.turn == v.last_turn),
            skill_visit_turn: v.skill_visit_turn,
            card_bonds: std::array::from_fn(|i| v.card_bonds[i]),
            ryoka_npc_bond: v.card_bonds[8],
            permanent_levels: v.permanent_levels,
            max_vital: v.max_vital,
            is_qie_zhe: v.is_qie_zhe,
            zhong_ma_blue: v.zhong_ma_blue,
            hud_stats,
            uaf_finish: race.pending_uaf_finish(game),
            uaf_history: v.uaf.history.checkpoint(v.last_turn),
            levels_before_gap: v.uaf.levels_before_gap,
            before_action: v.uaf.before_restored_action.as_ref()
                .map(|before| Box::new(before.checkpoint(v.last_turn.saturating_sub(1)))),
            action_evidence: v.uaf.before_restored_action.as_ref().map(|_| v.uaf.evidence),
            aptitudes: aptitudes
                .current()
                .filter(|r| {
                    !r.stale && r.epoch == identity.source_epoch && r.run_id == identity.run_id
                })
                .map(|r| Grades {
                    turn: r.turn,
                    provenance: r.provenance,
                    grades: r.grades,
                }),
        }
    }

    /// Loading and writing use exactly the same checks and public failure codes.
    pub(super) fn validate(&self) -> Result<(), &'static str> {
        if self.version != VERSION { return Err("unsupported_version"); }
        if self.scenario != ScenarioKind::Uaf { return Err("scenario_mismatch"); }
        if !(1..=ScenarioKind::Uaf.max_turn()).contains(&self.last_turn) { return Err("invalid_turn"); }
        if self.hud_stats.iter().all(Option::is_none) { return Err("missing_stats"); }
        if self.uma_id.is_some_and(|id| id <= 0) { return Err("invalid_trainee"); }
        if self.uma_id.is_none() && self.complete_deck().is_none() { return Err("missing_identity"); }
        if self.deck_slots.iter().enumerate().any(|(i, slot)| slot.is_some_and(|s|
            s.slot != i || s.limit_break.is_some_and(|lb| lb > 4)
                || s.card_id.is_some_and(|id| !(1..=999_999).contains(&id))))
        {
            return Err("invalid_deck");
        }
        if self.card_bonds.iter().flatten().chain(&self.ryoka_npc_bond).any(|&b| b > 100) {
            return Err("invalid_bond");
        }
        if self.permanent_levels.iter().flatten().any(|l| !(1..=5).contains(l))
            || self.max_vital.is_some_and(|v| !(1..=150).contains(&v))
            || self.aptitudes.is_some_and(|g| !g.valid(self.last_turn))
        {
            return Err("invalid_training_state");
        }
        if self.alarm_race.is_some_and(|r| r.turn != self.last_turn)
            || self.alarm_declined_turn.is_some_and(|t| t != self.last_turn)
            || self.skill_visit_turn.is_some_and(|t| t > self.last_turn)
            || self.uaf_finish.is_some_and(|r| r.turn != self.last_turn || !(1..=18).contains(&r.rank))
        {
            return Err("invalid_turn_history");
        }
        if !self.uaf_history.valid_checkpoint(self.last_turn)
            || self.levels_before_gap.iter().flatten().flatten().any(|lv| !(1..=100).contains(lv))
            || self.before_action.as_ref().is_some_and(|before|
                self.last_turn <= 1 || !before.valid_checkpoint(self.last_turn - 1))
            || self.action_evidence.is_some_and(|evidence| !evidence.valid())
        {
            return Err("invalid_uaf_history");
        }
        Ok(())
    }

    /// Whether the live stats can follow from the saved ones. An event can take a little away.
    /// `None` = no stat can be read yet.
    pub(super) fn matches_hud(&self, hud: &uma_vision::VisionTurnObservation) -> Option<bool> {
        self.hud_stats.iter().zip(hud.five_status)
            .filter_map(|(saved, live)| Some(live?.saturating_add(50) >= (*saved)?))
            .reduce(|a, b| a && b)
    }

    /// Everything a running program would still know in this turn, or in a later one.
    pub(super) fn apply(
        &self, tracker: &mut VisionCareerTracker, turn: u16, scene: SceneId, controls: &ObservedControls,
    ) -> Restored {
        tracker.uma_id = self.uma_id;
        // The live formation can be visible before the first dated page.
        for (current, saved) in tracker.deck_slots.iter_mut().zip(self.deck_slots) {
            let Some(saved) = saved else { continue };
            let live = current.get_or_insert_with(|| saved.observed());
            live.card_id = live.card_id.or(saved.card_id);
            live.limit_break = live.limit_break.or(saved.limit_break);
        }
        tracker.prep_seen = self.prep_seen;
        tracker.started_from_turn1 = self.started_from_turn1;
        tracker.log.clone_from(&self.log);
        tracker.luck = Default::default();
        tracker.zhong_ma_blue = self.zhong_ma_blue;
        tracker.alarms_used_in_run = self.alarms_used_in_run;
        tracker.free_alarms_in_run = self.free_alarms_in_run;
        tracker.skill_visit_turn = self.skill_visit_turn;
        tracker.card_bonds[..8].copy_from_slice(&self.card_bonds);
        tracker.card_bonds[8] = self.ryoka_npc_bond;
        tracker.permanent_levels = self.permanent_levels;
        tracker.max_vital = self.max_vital;
        tracker.is_qie_zhe = self.is_qie_zhe;
        let exact = self.last_turn == turn;
        tracker.uaf.levels_before_gap = self.levels_before_gap;
        if turn > self.last_turn + 1 {
            // Another career can have come this far by now. The formation page and the sport
            // levels tell.
            tracker.uaf.career_doubted = true;
            // A formation seen before this date must not suppress the new check.
            tracker.uaf.deck_seen = false;
            let known = self.before_action.as_deref().unwrap_or(&self.uaf_history);
            if !known.level_drift_dirty {
                tracker.uaf.levels_before_gap = Some(known.sport_levels);
            }
        }
        tracker.uaf.history = self.uaf_history.clone();
        tracker.uaf.before_restored_action.clone_from(&self.before_action);
        tracker.uaf.evidence = self.action_evidence.unwrap_or_default();
        let history = &mut tracker.uaf.history;
        if exact {
            tracker.alarm_race = self.alarm_race;
            tracker.alarm_declined_turn = self.alarm_declined_turn;
            // The turn is open again, so the choice was not made. The ledger decides about a training.
            if matches!(scene, SceneId::CultivationLobby | SceneId::Training) {
                history.pending_action.take_if(|a| !a.kind.is_committed());
            }
        }
        // Nobody saw whether the game took the action. A finish was seen.
        tracker.uaf.doubted_action = history.pending_action.clone().filter(|a| a.kind != PendingUafActionKind::ObservedRace);
        if !exact {
            if let Some(result) = self.uaf_finish {
                history.record_race(result);
                // Files from before the action was kept.
                history.pending_action.get_or_insert(PendingUafAction {
                    turn1: result.turn,
                    kind: PendingUafActionKind::ObservedRace,
                });
            }
            // A dated but unreadable frame can have opened a provisional turn.
            // This restore advances the saved action, so the next observation
            // must not advance it again from that earlier frame.
            tracker.bundle.take_if(|b| b.turn != turn);
            crate::vision_career_uaf::advance_uaf_turn(tracker, self.last_turn, turn, controls);
        }
        tracker.alarm_run_verified = exact && self.alarm_run_verified;
        tracker.alarm_race_verified = exact && self.alarm_race_verified;
        Restored {
            grades: self.aptitudes,
            uaf_finish: self.uaf_finish.filter(|_| exact),
            entered_race: self.entered_race.filter(|_| exact),
        }
    }
}
