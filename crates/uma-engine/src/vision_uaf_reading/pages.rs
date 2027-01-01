//! Where to look for current observations. Automatic reading and follow
//! guidance use the same plan, but only automatic reading navigates.
use super::{FollowMissing, ReadingNeeds, VisionCareerTracker};
use uma_core::SceneId;

/// Derived from the current observation only. Never stored in career history.
#[derive(Default)]
pub(crate) struct ReadingPlan {
    pub tiles: u8,
    pub header: bool,
    pub formation: bool,
    pub conditions: bool,
    pub overview: bool,
    pub results: bool,
    pub outing: bool,
    hud: bool,
}

impl ReadingPlan {
    pub fn needs_overview(&self) -> bool {
        self.overview || self.results
    }

    pub fn via_lobby(&self) -> bool {
        self.hud || self.formation || self.conditions || self.needs_overview() || self.outing
    }
}

impl VisionCareerTracker {
    /// Recheck an incomplete board once when a file or card table is
    /// also missing. Only the fault can stop further observation.
    pub(crate) fn retry_plan(&self, needs: &ReadingNeeds) -> Option<ReadingPlan> {
        let plan = self.reading_plan(&needs.items, self.bundle.as_ref().map(|b| b.turn), None);
        let first = !self.uaf.reading.reread && (plan.tiles != 0 || plan.header || plan.via_lobby());
        (first || !needs.has_fault()).then_some(plan)
    }

    /// An initial scan may move on to other sources. On a return to a
    /// requested page keep observing it until its numbers have settled.
    pub(crate) fn requested_pages(&self) -> ReadingPlan {
        self.reading_plan(&self.uaf.reading.missing, self.bundle.as_ref().map(|b| b.turn), None)
    }

    pub(crate) fn reading_plan(
        &self, missing: &[FollowMissing], turn: Option<u16>, badge: Option<bool>,
    ) -> ReadingPlan {
        let mut plan = ReadingPlan::default();
        let history = &self.uaf.history;
        for item in missing.iter().filter(|m| m.blocking) {
            match item.code.as_str() {
                "training_slot" | "training_gain" | "training_skill_points" | "training_failure_rate"
                | "training_preview" | "training_person" | "training_level_gain" | "training_vital_change"
                | "training_partner_multiplier" | "npc_bonds" => {
                    if let Some(slot @ 0..5) = item.slot { plan.tiles |= 1 << slot; }
                }
                "training_color" | "training_restriction" | "consultation_count" | "heat_charges" => plan.header = true,
                "turn_date" | "vitality" | "max_vitality" | "stat_cap" | "mood" | "stat_value" | "skill_points" => plan.hud = true,
                "career_changed" | "trainee_identity" | "deck_overview" | "support_card_id" | "support_limit_break" => plan.formation = true,
                "conditions" => plan.conditions = true,
                "sport_level" | "color_totals" => plan.overview = true,
                "tournament_wins" => plan.results = true,
                "friend_stage" | "friend_encounter" | "support_bond" => {
                    if item.code == "friend_stage" && !history.friend_unlisted
                        && !turn.is_some_and(uma_core::uaf_is_summer_camp)
                    {
                        match badge.or(history.friend_badge) {
                            Some(true) => plan.outing = true,
                            None => plan.hud = true,
                            Some(false) => {}
                        }
                    }
                    // A card number is not a training number. Only a page
                    // where we actually saw that portrait can supply the bond.
                    let slot = if item.code == "support_bond" { item.slot }
                        else { crate::vision_uaf_state::friend_slot(&self.deck_slots) };
                    if let (Some(card), Some(b)) = (slot, &self.bundle) {
                        for (i, tile) in b.tiles.iter().enumerate() {
                            if tile.iter().flat_map(|t| &t.partners).any(|p| p.deck_slot == Some(card) && p.bond_pct.is_none()) {
                                plan.tiles |= 1 << i;
                            }
                        }
                    }
                }
                // Missing stat caps have their own page. Stars alone,
                // past actions and finished tournaments have no page to visit.
                _ => {}
            }
        }
        if let Some(b) = &self.bundle { plan.tiles &= b.target_mask; }
        plan
    }

    /// After one baseline check, keep reading a missing tile where it is.
    /// A blocked preview does not invalidate the other four.
    pub(crate) fn look_again(&mut self, plan: &ReadingPlan, scene: SceneId) {
        let first = !std::mem::replace(&mut self.uaf.reading.reread, true);
        if plan.conditions { self.uaf.conditions.reopen(); }
        if plan.needs_overview() { self.uaf.history.panel_peek_attempted_key = None; }
        if plan.formation { self.uaf.deck_attempts = 0; }
        if plan.outing { self.uaf.outing = Default::default(); }
        let Some(b) = self.bundle.as_mut() else { return };
        let again = if plan.tiles == 0 && plan.header { b.target_mask.isolate_lowest_one() } else { plan.tiles };
        for i in (0..5).filter(|i| again & (1 << i) != 0) {
            (b.tiles[i], b.rule_tiles[i], self.uaf.history.tile_level_gains[i]) = (None, None, None);
        }
        b.swept_mask &= !again;
        b.unread_mask &= !again;
        if again != 0 { b.sweep_complete = false; }
        // Waiting for mood or caps on the lobby must not erase a valid
        // vitality reading and manufacture a new input revision every frame.
        if scene != SceneId::CultivationLobby && (first || plan.via_lobby()) {
            (b.lobby_vital, b.lobby_vital_pct) = (None, None);
        }
    }
}
