//! Complete UAF observations before releasing the current turn to the router.
pub(crate) mod comparison;
mod pages;
use crate::follow::FollowMissing;
use crate::vision_career::{VisionCareerTracker, VisionTurnBundle};
use crate::vision_uaf_state::VisionUafHistory;
use uma_brain::{UafDecision, UafTurnInput};
use uma_core::SnapshotIdentity;

/// The levels have been read and cannot settle a tournament that is over.
pub(crate) const TOURNAMENT_WINS_LOST: &str = "tournament_wins_lost";

/// What was chosen, and for which reading of the turn.
#[derive(Debug)]
pub(crate) struct Decided {
    pub identity: SnapshotIdentity,
    pub input_rev: u64,
    pub decision: UafDecision,
}

#[cfg(test)]
impl Decided {
    pub(crate) fn fixture(identity: SnapshotIdentity, action: uma_core::UafAction) -> Self {
        Self { identity, input_rev: 1, decision: UafDecision {
            forecast: None,
            source: uma_brain::UafDecisionSource::Search { revision: "r83".into(), rollouts: 1 }, action,
            value_mean: 0., value_stdev: 0., value: 0., top_candidates: Vec::new(), elapsed_ms: 0.,
        } }
    }
}

#[derive(Debug, Default)]
pub(crate) struct UafReading {
    /// Holds until the turn passes, a swap is made, the player takes over or a card differs.
    pub decided: Option<Decided>,
    /// The outstanding readings, or the fault which stopped the solver.
    pub missing: Vec<FollowMissing>,
    /// Whether this board has already returned through the lobby to fill a gap.
    pub reread: bool,
    /// The turn page gave this turn to a race. Kept for the race list, which
    /// no longer shows what decided it.
    pub race_turn: bool,
    pub scope: Option<(String, u16, u8)>,
    /// How long this board has waited for the search.
    pub search_ms: u64,
    /// Most cases answered while waiting in this scope, even across changes of board.
    pub search_progress: usize,
    pub comparison: Option<comparison::Comparison>,
}

impl UafReading {
    /// The choice as the page shows it.
    pub(crate) fn advice(&self) -> Option<crate::DecisionAdvice> {
        self.decided.as_ref().map(|d| crate::advice::uaf_summary(&d.identity, d.input_rev, &d.decision))
    }

    pub fn bind(&mut self, run: &str, turn: u16, consults: u8) {
        let next = (run.to_owned(), turn, consults);
        if self.scope.as_ref() != Some(&next) {
            *self = Self {
                scope: Some(next),
                ..Default::default()
            };
        }
    }

    pub(crate) fn paused_missing(&self, detail: &str) -> Vec<FollowMissing> {
        if !detail.starts_with("uaf_input_incomplete:") {
            return Vec::new();
        }
        self.missing
            .iter()
            .cloned()
            .map(|mut item| {
                item.blocking = true;
                item
            })
            .collect()
    }

}

impl VisionCareerTracker {
    /// The page of a swap shows other cards than the trainings did.
    pub(crate) fn forget_board(&mut self) {
        self.uaf.reading.decided = None;
        (self.uaf.history.training_colors, self.uaf.history.tile_level_gains) = ([None; 5], [None; 5]);
        self.refresh_uaf_board();
    }
}

#[derive(Debug, Default)]
pub(crate) struct ReadingNeeds {
    pub raw: Vec<String>,
    pub items: Vec<FollowMissing>,
    /// Only for the current comparison. Impossible caps need a new reading.
    star_cases: Option<[[i16; 5]; 2]>,
}

impl ReadingNeeds {
    /// A missing trainee can still reveal both her growth and her calendar.
    /// Broken installation data or a solver failure cannot be repaired by a game restart.
    pub(crate) fn has_fault(&self) -> bool {
        self.items.iter().any(|m| m.blocking && match m.code.as_str() {
            "trainee_growth" | "race_calendar" => !self.items.iter().any(|i| i.code == "trainee_identity"),
            "support_card_effects" | "game_data_missing" | "model_unavailable"
            | "model_inference_failed" | "no_legal_actions" => true,
            _ => false,
        })
    }

    /// Nothing is missing that the network needs.
    pub(crate) fn complete(&self) -> bool {
        !self.items.iter().any(|item| item.blocking)
    }

    pub(crate) fn need(&mut self, raw: &str, code: &str, slot: Option<usize>, blocking: bool) {
        if !self.raw.iter().any(|v| v == raw) {
            self.raw.push(raw.into());
        }
        let item = FollowMissing::new(code, slot, blocking);
        if !self.items.contains(&item) {
            self.items.push(item);
        }
    }

    pub fn inspect(tracker: &VisionCareerTracker, input: &UafTurnInput, db: Option<&uma_brain::CardDatabase>) -> Self {
        let b = tracker.bundle.as_ref().expect("assembled UAF career");
        let mut needs = Self::default();
        for (missing, raw, code, blocking) in [
            (!(1..=78).contains(&b.turn), "turn", "turn_date", true),
            (b.lobby_vital_pct.is_none(), "vital", "vitality", true),
            (input.mood.is_none(), "mood", "mood", true),
            (input.skill_pt.is_none(), "skill_pt", "skill_points", true),
            (
                input.state.consultations_remaining.is_none(),
                "uaf_consultations_remaining",
                "consultation_count",
                true,
            ),
            (b.restriction.is_none(), "training_restriction", "training_restriction", true),
            (
                input.max_vital.is_none(),
                "max_vital",
                "max_vitality",
                false,
            ),
        ] {
            if missing {
                needs.need(raw, code, None, blocking);
            }
        }
        needs.slots(&input.stats_disp, "five_status", "stat_value", true);
        needs.slots(
            &input.state.training_colors,
            "uaf_training_colors",
            "training_color",
            true,
        );
        // The model has no mark for an unread limit and would take the one of a new trainee.
        needs.slots(&input.caps_disp, "stat_caps", "stat_cap", true);
        needs.slots(
            &input.state.sport_levels,
            "uaf_sport_levels",
            "sport_level",
            false,
        );
        for (slot, card) in input.cards.iter().enumerate() {
            if card.friendship.is_none() {
                needs.need(
                    &format!("bond_{}", slot + 1),
                    "support_bond",
                    Some(slot),
                    false,
                );
            }
        }
        needs.tiles(b, input, &tracker.uaf.history);
        let types = crate::vision_uaf_state::card_types(&tracker.deck_slots, db);
        if let Err(mask) = tracker.uaf.history.previous_from_gains(b.turn, &b.tiles, &types) {
            for slot in (0..5).filter(|i| mask & b.target_mask & (1 << i) != 0) {
                needs.need(&format!("tile_{}", slot + 1), "training_level_gain", Some(slot), true);
            }
        }
        // Nobody else stands on two trainings, so one of these pages was misread.
        let places = |slot: usize| tracker.deck_slots[slot].as_ref().and_then(|c| c.card_id).zip(input.cards[slot].friendship)
            .map_or(1, |(id, bond)| crate::vision_uaf_state::places(id, bond));
        for (at, most) in input.cards.iter().enumerate().map(|(i, c)| (c.at_train, places(i)))
            .chain(input.npcs.iter().map(|n| (n.at_train, 1)))
        {
            if at.iter().filter(|&&on| on).count() > most {
                for slot in (0..5).filter(|&slot| at[slot]) {
                    needs.need(&format!("tile_{}", slot + 1), "training_person", Some(slot), true);
                }
            }
        }
        for name in input.unconfirmed_for_shared() {
            needs.unconfirmed(name, input);
        }
        if input.zhong_ma_blue.is_none()
            && let [Some(a), Some(b), Some(c), Some(d), Some(e)] = input.caps_disp
        {
            let count = crate::vision_aptitudes::INHERITANCE_TURNS.iter().filter(|&&t| t <= input.turn).count();
            needs.star_cases = uma_vision::legacy_factors::star_scenarios([a, b, c, d, e], count as u8);
            if needs.star_cases.is_none() {
                needs.need("stat_caps", "stat_cap", None, true);
            }
        }
        // An outing dates every sport, even when a prior unseen gain is still unexplained.
        if tracker.uaf.history.level_drift_dirty && !needs.items.iter().any(|m| m.code == "sport_level") {
            needs.need("uaf_sport_levels", "sport_level", None, true);
        }
        if tracker.uaf.history.wins_lost(b.turn) {
            for item in needs.items.iter_mut().filter(|item| item.code == "tournament_wins") {
                item.code = TOURNAMENT_WINS_LOST.into();
            }
        }
        // Someone on a training shows the bond there, so that page is read again.
        for (i, tile) in b.tiles.iter().enumerate() {
            if tile.iter().flat_map(|t| &t.partners).filter_map(|p| p.npc_slot)
                .any(|npc| input.npcs.get(npc).is_some_and(|p| p.friendship.is_none()))
            {
                needs.need(&format!("tile_{}", i + 1), "npc_bonds", Some(i), true);
            }
        }
        needs
    }

    /// The model asks for it, so it counts as missing under the name the page shows.
    fn unconfirmed(&mut self, name: &str, input: &UafTurnInput) {
        let code = match name {
            "uaf_sport_levels" => "sport_level",
            "uaf_color_totals" => "color_totals",
            "vital" if input.max_vital.is_none() => "max_vitality",
            "vital" => "vitality",
            "skill_pt" => "skill_points",
            other => other,
        };
        if name != "training_preview" {
            // The page that lacks it may be named already.
            for item in self.items.iter_mut().filter(|item| item.code == code) {
                item.blocking = true;
            }
            if !self.items.iter().any(|item| item.code == code) {
                self.need(name, code, None, true);
            }
            return;
        }
        for slot in (0..5).filter(|&i| input.allowed_train_mask & (1 << i) != 0
            && input.tiles[i].is_none_or(|t| !t.is_complete()))
        {
            // A missing maximum prevents conversion of every vitality change.
            // A missing mood prevents calculation of every partner multiplier.
            // Slot, rewards and failure rate already have their own blocking items.
            if (input.mood.is_none() || input.max_vital.is_none())
                && !self.items.iter().any(|item| item.slot == Some(slot)
                    && matches!(item.code.as_str(), "training_vital_change" | "training_level_gain"))
            {
                continue;
            }
            self.need(name, code, Some(slot), true);
        }
    }

    fn slots<T>(&mut self, values: &[Option<T>], raw: &str, code: &str, blocking: bool) {
        for (slot, value) in values.iter().enumerate() {
            if value.is_none() {
                self.need(raw, code, Some(slot), blocking);
            }
        }
    }

    pub(crate) fn formation(
        &mut self,
        tracker: &VisionCareerTracker,
        db: Option<&uma_brain::CardDatabase>,
    ) -> Vec<uma_brain::uaf_input::MissingCard> {
        if tracker.uma_id.is_none() {
            self.need("trainee_identity", "trainee_identity", None, true);
        }
        if db.is_none() {
            self.need("game_data_missing", "game_data_missing", None, true);
        }
        if tracker.uaf.career_doubted {
            // Nothing on record is known to belong to this career.
            self.need("uaf_card_params", "career_changed", None, true);
            return Vec::new();
        }
        if tracker.deck_slots.iter().all(Option::is_none) {
            self.need("uaf_card_params", "deck_overview", None, true);
        }
        let mut missing_cards = Vec::new();
        for (i, card) in tracker.deck_slots.iter().enumerate() {
            let id = card.as_ref().and_then(|c| c.card_id);
            let lb = card
                .as_ref()
                .and_then(|c| c.limit_break)
                .filter(|&v| v <= 4);
            if id.is_none() {
                self.need("uaf_card_params", "support_card_id", Some(i), true);
            }
            if lb.is_none() {
                self.need("uaf_card_params", "support_limit_break", Some(i), true);
            }
            if let (Some(card_id), Some(limit_break), Some(db)) = (id, lb, db)
                && !db.has_effects(card_id as i32)
            {
                self.need("support_card_missing", "support_card_effects", Some(i), true);
                missing_cards.push(uma_brain::uaf_input::MissingCard { card_id, limit_break });
            }
        }
        missing_cards
    }

    fn tiles(&mut self, b: &VisionTurnBundle, input: &UafTurnInput, history: &VisionUafHistory) {
        for (i, detail) in b.tiles.iter().enumerate() {
            let name = format!("tile_{}", i + 1);
            let eligible = b.target_mask & (1 << i) != 0;
            if matches!(b.restriction, Some(uma_brain::TrainingRestriction::Only(k)) if k < 5 && usize::from(k) != i) {
                // The story closed this training. The search takes the turn without it.
                if detail.is_none() {
                    self.items.push(FollowMissing::new("training_slot", Some(i), false));
                }
                continue;
            }
            let Some(d) = detail else {
                self.need(&name, "training_slot", Some(i), eligible);
                continue;
            };
            if !VisionUafHistory::identified_partners(&d.partners) {
                self.need(&name, "training_person", Some(i), eligible);
            }
            if d.stat_gains.iter().any(Option::is_none) {
                self.need(&name, "training_gain", Some(i), eligible);
            }
            if d.skill_pt_gain.is_none() {
                self.need(&name, "training_skill_points", Some(i), eligible);
            }
            if d.fail_rate.is_none() {
                self.need(&name, "training_failure_rate", Some(i), eligible);
            }
            if d.vital_delta_pct.is_none() {
                self.need(&name, "training_vital_change", Some(i), false);
            }
            if history.level_gain(i, b.turn).is_none() {
                self.need(&name, "training_level_gain", Some(i), false);
            }
            if input.mood.is_some() && input.tiles[i].is_some_and(|tile| tile.card_multiplier.is_none()) {
                self.need(&name, "training_partner_multiplier", Some(i), false);
            }
        }
    }

    pub fn model_failure(&mut self, raw: &str) {
        if let Some(slot) = uma_brain::refused_training(raw) {
            return self.need(&format!("tile_{}", slot + 1), "training_slot", Some(slot), true);
        }
        let (raw, code) = match raw {
            "uaf_solver_model_unattached" => (raw, "model_unavailable"),
            "uaf_no_legal_actions" => (raw, "no_legal_actions"),
            // The search has already asked twice. Another picture cannot help it.
            "uaf_search_no_answer" | "uaf_search_timeout" => ("uaf_search_no_answer", "model_inference_failed"),
            _ => ("uaf_inference_failed", "model_inference_failed"),
        };
        self.need(raw, code, None, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_training_number_names_the_page_to_read_again() {
        for (reason, raw) in [
            ("uaf_search_invalid: features[517]", "tile_1"),
            ("uaf_search_invalid: features[551]", "tile_5"),
            ("uaf_search_invalid: features[555]", "tile_4"),
            ("uaf_search_invalid: features[562] inconsistent", "tile_1"),
            ("uaf_search_invalid: features[576]", "tile_5"),
            ("uaf_search_invalid: features[567]", "uaf_inference_failed"),
            ("uaf_search_invalid: stats/caps", "uaf_inference_failed"),
            ("uaf_search_exited", "uaf_inference_failed"),
            ("uaf_search_timeout", "uaf_search_no_answer"),
            ("uaf_search_no_answer", "uaf_search_no_answer"),
        ] {
            let mut needs = ReadingNeeds::default();
            needs.model_failure(reason);
            assert_eq!(needs.raw, [raw], "{reason}");
        }
    }

    #[test]
    fn a_new_turn_or_a_swap_ends_the_choice_and_grants_another_second_look() {
        let mut reading = UafReading::default();
        for (turn, swaps) in [(8, 0), (8, 1), (9, 0)] {
            reading.bind("career", turn, swaps);
            assert!(!reading.reread && reading.scope.is_some());
            reading.reread = true;
            reading.bind("career", turn, swaps);
            assert!(reading.reread, "the same board keeps it");
        }
    }
}
