use uma_brain::{RuleTraining, RuleTurnInput};
use uma_vision::ObservedTileDetail;
use crate::vision_career::{VisionCareerTracker, VisionParityStatus, VisionTurnBundle};

impl VisionTurnBundle {
    pub(crate) fn matches_turn(&self, game: &crate::CommittedSnapshot) -> bool {
        self.turn == game.turn
            && self.source_epoch == game.identity.source_epoch
            && self.instance_id == game.identity.instance_id
            && self.run_id == game.identity.run_id
            && self.scenario == game.scenario
    }
}

impl VisionCareerTracker {
    pub fn deck_identified(&self) -> bool {
        self.deck_slots
            .iter()
            .all(|s| s.as_ref().is_some_and(|d| d.card_id.is_some()))
    }

    /// What the pages of the turn the snapshot was taken on have shown.
    pub(crate) fn turn_bundle(&self, game: &crate::CommittedSnapshot) -> Option<&VisionTurnBundle> {
        self.bundle.as_ref().filter(|b| b.matches_turn(game))
    }

    pub(crate) fn assemble_uaf_input(
        &self,
        races: &uma_core::RaceScheduleConfig,
        catalog: Option<&uma_brain::GameCatalog>,
        card_db: Option<&uma_brain::CardDatabase>,
        profile: crate::vision_career_uaf::UafProfile<'_>,
    ) -> Option<(uma_brain::UafTurnInput, crate::vision_uaf_reading::ReadingNeeds)> {
        let mut input = self.uaf.history.build_input(
            self.bundle.as_ref()?, self.build_rule_turn(),
            &self.deck_slots, &self.card_bonds, self.zhong_ma_blue, card_db,
        );
        if self.friend_finished() {
            input.friend.outings_used = 5;
        } else {
            input.friend.stage_known &= !self.friend_unproven(input.turn);
        }
        let mut needs = crate::vision_uaf_reading::ReadingNeeds::inspect(self, &input, card_db);
        input.missing_cards = needs.formation(self, card_db);
        crate::vision_career_uaf::apply_uaf_static_fields(
            &mut input,
            &mut needs,
            races,
            catalog,
            card_db,
            self,
            profile,
        );
        Some((input, needs))
    }

    #[cfg(test)]
    pub(crate) fn build_uaf_output_with_static(
        &self,
        races: &uma_core::RaceScheduleConfig,
        catalog: Option<&uma_brain::GameCatalog>,
        card_db: Option<&uma_brain::CardDatabase>,
        profile: crate::vision_career_uaf::UafProfile<'_>,
    ) -> Option<(uma_brain::UafTurnInput, bool, Vec<String>)> {
        let (input, needs) = self.assemble_uaf_input(races, catalog, card_db, profile)?;
        Some((input, needs.complete(), needs.raw))
    }

    pub fn build_rule_turn(&self) -> RuleTurnInput {
        let Some(b) = &self.bundle else {
            return RuleTurnInput::default();
        };
        RuleTurnInput {
            fresh: true,
            turn: Some(b.turn),
            stats: b.stats,
            vitality: b.vital_pct_rounded().and_then(|v| u8::try_from(v).ok()),
            mood: b.mood,
            illness: b.illness,
            remaining_turns: Some(b.scenario.max_turn().saturating_sub(b.turn)),
            mandatory_race: b.mandatory_race,
            trainings: b.rule_tiles.clone(),
            restriction: b.restriction,
        }
    }

    pub(crate) fn observation_status(&self, solver_tier: &str, degradation_reason: Option<&str>,
        missing_fields: Vec<String>) -> VisionParityStatus {
        let (swept, target) = self.bundle.as_ref().map_or((0, 0), |b| (b.swept_mask & b.target_mask, b.target_mask));
        VisionParityStatus {
            solver_tier: solver_tier.to_owned(),
            swept_slots: swept.count_ones() as u8,
            target_slots: target.count_ones() as u8,
            deck_identified: self.deck_identified(),
            tracking_from_turn1: self.started_from_turn1,
            degradation_detail: degradation_reason.map(|reason| {
                if missing_fields.is_empty() { reason.to_owned() } else { missing_fields.join(", ") }
            }),
            friend_lost: self.uaf.history.doubt.lost.filter(|_| missing_fields.iter().any(|f| f == "friend_stage")),
            missing_fields,
            missing_cards: Vec::new(),
            degradation_reason: degradation_reason.map(str::to_owned),
        }
    }
}

/// The sweep and both consumers require the same observed rewards, including explicit zeros.
pub(crate) fn tile_rewards(d: &ObservedTileDetail) -> Option<([u16; 5], u16, u8)> {
    let [speed, stamina, power, guts, wit] = d.stat_gains;
    Some(([speed?, stamina?, power?, guts?, wit?], d.skill_pt_gain?, d.fail_rate?))
}

/// Unfinished automatic readings live only on their turn's board, apart from accepted trainings.
pub(crate) type PreviewReads = [Option<(u64, PreviewRewards)>; 5];

#[derive(Debug, Clone, Copy)]
pub(crate) struct PreviewRewards {
    gains: [Option<u16>; 5],
    skill: Option<u16>,
    failure: Option<u8>,
    facility: Option<u8>,
    vitality: Option<f32>,
    people: usize,
}

impl PreviewRewards {
    pub(crate) fn of(tile: &ObservedTileDetail) -> Self {
        Self {
            gains: tile.stat_gains, skill: tile.skill_pt_gain, failure: tile.fail_rate,
            facility: tile.facility_level, vitality: tile.vital_delta_pct, people: tile.partners.len(),
        }
    }

    /// Fill hidden numbers only when all the numbers shown together agree.
    pub(crate) fn fill(self, tile: &mut ObservedTileDetail) -> bool {
        if self.people != tile.partners.len()
            || self.gains.iter().zip(tile.stat_gains).any(|(&a, b)| differs(a, b))
            || differs(self.skill, tile.skill_pt_gain) || differs(self.failure, tile.fail_rate)
            || differs(self.facility, tile.facility_level) || differs(self.vitality, tile.vital_delta_pct)
        {
            return false;
        }
        for (gain, known) in tile.stat_gains.iter_mut().zip(self.gains) {
            *gain = gain.or(known);
        }
        tile.skill_pt_gain = tile.skill_pt_gain.or(self.skill);
        tile.fail_rate = tile.fail_rate.or(self.failure);
        tile.facility_level = tile.facility_level.or(self.facility);
        tile.vital_delta_pct = tile.vital_delta_pct.or(self.vitality);
        true
    }
}

pub(crate) fn differs<T: PartialEq>(previous: Option<T>, observed: Option<T>) -> bool {
    previous.zip(observed).is_some_and(|(a, b)| a != b)
}

impl VisionCareerTracker {
    /// A burst and the ordinary sweep can see different numbers under the same effect.
    /// Always check the partners in the current picture, never those from an earlier reading.
    pub(crate) fn read_preview(
        &mut self, slot: usize, frame: u64, controls: &crate::ObservedControls, refs: crate::PartnerReferences<'_>,
    ) -> Option<ObservedTileDetail> {
        let b = self.bundle.as_ref()?;
        let fresh = controls.selected_tile_detail.as_ref()?;
        if fresh.slot != slot || slot >= 5 || b.pending_previews() & (1 << slot) == 0
            || controls.selected_training.is_some_and(|s| s != slot as i32)
            || controls.hud_turn.as_ref().and_then(|h| h.turn).is_some_and(|turn| turn != b.turn)
        {
            return None;
        }
        let mut detail = fresh.clone();
        if let Some((previous, rewards)) = b.preview_reads[slot] {
            if frame <= previous { return None; }
            rewards.fill(&mut detail);
        }
        let ready = tile_rewards(&detail).is_some() && !refs.partners_unsettled(self, fresh);
        self.bundle.as_mut()?.preview_reads[slot] = (!ready).then(|| (frame, PreviewRewards::of(&detail)));
        ready.then_some(detail)
    }
}

pub(crate) fn friendship_training(p: &uma_vision::ObservedPartner, slot: usize) -> bool {
    p.is_rainbow == Some(true)
        || (slot < 5 && p.card_type == Some(slot as u8) && p.bond_pct.is_some_and(|bond| bond >= 80))
}

pub(crate) fn to_rule_training(d: &ObservedTileDetail) -> Option<RuleTraining> {
    let (gains, skill_points, failure_rate) = tile_rewards(d)?;
    let mut low_bonds = 0u8;
    let mut hints = 0u8;
    let mut rainbows = 0u8;
    for p in &d.partners {
        if p.low_bond == Some(true) {
            low_bonds = low_bonds.saturating_add(1);
        }
        if p.has_hint == Some(true) {
            hints = hints.saturating_add(1);
        }
        if friendship_training(p, d.slot) {
            rainbows = rainbows.saturating_add(1);
        }
    }
    Some(RuleTraining {
        gains,
        skill_points,
        low_bonds,
        hints,
        rainbows,
        failure_rate: Some(failure_rate),
    })
}
