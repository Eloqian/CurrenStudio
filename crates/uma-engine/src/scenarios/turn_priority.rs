//! Shared priorities on the two pages that can select the next career action.
use super::{RunResults, ScenarioContext, career_actions, stop, tap, wait};
use uma_brain::race_planner::{
    GoalRace, goal_in_window, optional_race_due, scenario_allows_optional_race_0based,
};
use uma_brain::{GameCatalog, RacePlanner, RuleAction};
use uma_core::{ActionIntent, ScenarioKind, SceneId, SkillBuyTiming, SnapshotIdentity};
use super::STOP_BEFORE_SKILLS;
use crate::vision_aptitudes::INHERITANCE_TURNS;

#[cfg(test)]
mod tests;

/// Keep visit history separate from checkpoints and purchase completion.
#[derive(Default)]
pub struct PreRaceSkillVisits {
    run: Option<SnapshotIdentity>,
    last_visit: Option<u16>,
    pending_race: Option<(u16, bool)>, // turn, mandatory
}

/// What a turn goes to before any training is compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TurnOwner {
    GoalRace,
    Tournament,
    PlannedRace,
    Infirmary,
}

impl ScenarioContext<'_> {
    pub(crate) fn turn_owner(&self) -> Option<TurnOwner> {
        if self.mandatory_race() {
            return Some(TurnOwner::GoalRace);
        }
        if self.tournament_entry().is_some() {
            return Some(TurnOwner::Tournament);
        }
        if self.optional_race() {
            return Some(TurnOwner::PlannedRace);
        }
        (self.screen.scene == SceneId::CultivationLobby
            && self.rule_turn.illness == Some(true)
            && self.rule_turn.remaining_turns.is_some_and(|n| n > 4)
            && self.infirmary_button.is_some()
            && !uma_core::uaf_is_summer_camp(self.game.turn))
        .then_some(TurnOwner::Infirmary)
    }

    /// Bind the controls needed before the training sweep. Today's extra list
    /// inspection is local to this context and never changes the solver calendar.
    pub fn bind_turn_priorities(
        &mut self,
        controls: &crate::ObservedControls,
        catalog: Option<&GameCatalog>,
        known_fans: Option<u32>,
    ) {
        if !self.config.races.target_races_by_turn.is_empty() {
            self.dated_race_plan = self.race_turn.map(|race| {
                RacePlanner::plan_with_catalog(race, &self.config.races, catalog)
            });
        }
        self.infirmary_button = controls.infirmary_button;
        self.skill_list.open = controls.skill_open;
        self.uaf.tournament_open = controls.uaf.tournament_open;
        self.goal_fan_urgency = controls.goal_fan_urgency;
        if let Some(turn0) = self.game.turn.checked_sub(1)
            && optional_race_due(
                self.game.scenario,
                turn0,
                &self.config.races,
                catalog,
                known_fans,
            )
        {
            self.plan_today(turn0);
        }
    }

    pub(crate) fn plan_today(&mut self, turn0: u16) {
        if let Err(index) = self.planned_race_turns.binary_search(&turn0) {
            self.planned_race_turns.insert(index, turn0);
        }
    }

    /// A dated visit belongs to the first lobby from its turn on that offers the
    /// shop. A lobby whose button was not read leaves it to the next one.
    fn dated_visit_due(&self, turn: u16, dates: &[u16]) -> bool {
        dates.iter().filter(|&&date| date <= turn).max()
            .is_some_and(|&date| self.last_skill_visit.is_none_or(|last| last < date))
    }

    fn skill_visit_due(&self, turn: u16, last: Option<u16>) -> bool {
        let prefs = &self.config.skill_prefs;
        match prefs.buy_timing {
            // An inheritance plays between two turns.
            SkillBuyTiming::AfterInheritance => self.dated_visit_due(turn, &INHERITANCE_TURNS),
            SkillBuyTiming::ChosenTurns => self.dated_visit_due(turn, &prefs.mid_run_buy_turns),
            SkillBuyTiming::BeforeRaces => self.race_visit_due(turn, last),
        }
    }

    /// A race that is worth a visit first, by points and turns since the last one.
    fn race_visit_due(&self, turn: u16, last: Option<u16>) -> bool {
        let prefs = &self.config.skill_prefs;
        self.game.valid_skill_pt().zip(prefs.pre_race_min_sp).is_some_and(|(sp, least)| sp >= least)
            && (self.mandatory_race() || self.optional_race()
                && last.is_none_or(|last| turn.saturating_sub(last) >= prefs.pre_race_spacing_turns))
    }

    /// Somebody can buy on this turn. The player needs no list to buy by hand.
    fn can_buy_on(&self, turn: u16) -> bool {
        self.config.prep.stop_before_skills || self.config.skill_prefs.can_buy_mid_career(turn)
    }

    /// The turn has a visit, but the player named no skill to buy.
    pub(crate) fn skill_visit_has_no_wishes(&self) -> bool {
        let Some(turn) = self.game.valid_turn() else { return false };
        !self.can_buy_on(turn)
            && matches!(self.screen.scene, SceneId::CultivationLobby | SceneId::Training)
            && self.skill_visit_due(turn, None)
    }

    /// Call on the shop and both turn pages. Only seeing the shop starts the
    /// interval. On return, restore today's race through its ordinary owner.
    pub fn skill_visit_intent(&mut self, visits: &mut PreRaceSkillVisits) -> Option<ActionIntent> {
        if !self.game.fresh || !self.screen.stable {
            return None;
        }
        let id = &self.game.identity;
        let turn = self.game.valid_turn()?;
        if visits.run.as_ref().is_none_or(|prev| {
            prev.instance_id != id.instance_id
                || prev.run_id != id.run_id
                || prev.source_epoch != id.source_epoch
        }) {
            *visits = PreRaceSkillVisits {
                run: Some(id.clone()),
                ..Default::default()
            };
        }
        if self.screen.scene == SceneId::SkillPurchase {
            visits.last_visit = Some(turn);
            return None;
        }
        visits.last_visit = visits.last_visit.max(self.last_skill_visit);
        if !matches!(
            self.screen.scene,
            SceneId::CultivationLobby | SceneId::Training
        ) {
            return None;
        }
        if visits.last_visit == Some(turn) {
            if let Some((pending, mandatory)) = visits.pending_race
                && pending == turn
            {
                if mandatory {
                    self.rule_turn.mandatory_race = Some(true);
                } else {
                    self.plan_today(turn - 1);
                }
            }
            return None;
        }
        let forced = self.mandatory_race();
        let prefs = &self.config.skill_prefs;
        let due = self.skill_visit_due(turn, visits.last_visit)
            && self.game.valid_skill_pt().is_some_and(|sp| sp > 0 && sp >= prefs.min_pt_to_buy);
        if !due || self.awaiting_receipt || !self.can_buy_on(turn) {
            return None;
        }
        let open = self.skill_list.open?;
        visits.pending_race = (forced || self.optional_race()).then_some((turn, forced));
        if self.config.prep.stop_before_skills {
            return Some(stop(STOP_BEFORE_SKILLS));
        }
        Some(tap(open, "open skill purchase"))
    }

    pub(crate) fn goal_fans_due(&self) -> bool {
        if self.goal_judged {
            return self.goal_race == Some(GoalRace::Fans);
        }
        // Without her fans only the time that is left can decide.
        let Some((left, 1..)) = self.goal_fan_urgency else {
            return false;
        };
        let Some(turn0) = self.game.turn.checked_sub(1) else {
            return false;
        };
        let lead = self.config.races.goal_check_lead_turns;
        if !self.config.races.target_races_by_turn.is_empty() {
            // The player's own races come first while one is left before the deadline.
            return goal_in_window(left, lead, false)
                && !self.planned_race_turns.iter().any(|&date| date > turn0 && date - turn0 < left);
        }
        let future = self.planned_race_turns.iter().any(|&date| {
            date > turn0
                && date - turn0 <= left
                && scenario_allows_optional_race_0based(self.game.scenario, date)
        });
        goal_in_window(left, lead, future)
    }

    /// The turn goes to a race or the tournament, so no training is compared.
    pub(crate) fn race_owns_turn(&self) -> bool {
        self.mandatory_race() || self.tournament_entry().is_some() || self.optional_race()
    }

    fn tournament_entry(&self) -> Option<crate::flow::Point> {
        self.uaf.tournament_open.filter(|_| {
            self.game.scenario == ScenarioKind::Uaf
                && self.screen.scene == SceneId::CultivationLobby
                && uma_core::UAF_TOURNAMENT_TURNS_1BASED.contains(&self.game.turn)
        })
    }

    pub(crate) fn mandatory_race(&self) -> bool {
        self.rule_turn.mandatory_race == Some(true)
            || self
                .race_turn
                .is_some_and(|race| race.turn == self.game.turn && race.is_goal_race_turn)
    }

    pub(crate) fn optional_race(&self) -> bool {
        let Some(turn0) = self.game.turn.checked_sub(1) else {
            return false;
        };
        if self.skipped_optional_race_turn
            || !scenario_allows_optional_race_0based(self.game.scenario, turn0)
        {
            return false;
        }
        // The career ends without it, so neither a plan nor a good training comes first.
        if self.goal_race.is_some() {
            return true;
        }
        let scheduled = self.planned_race_turns.binary_search(&turn0).is_ok();
        if !self.config.races.target_races_by_turn.is_empty() {
            let disqualified = uma_brain::race_planner::dated_aptitude(
                &self.config.races,
                self.dated_race_aptitudes.0,
                self.dated_race_aptitudes.1,
                None,
            ) == Some(false);
            return (scheduled && !disqualified) || self.goal_fans_due();
        }
        let plan = self.race_turn.filter(|race| race.turn == self.game.turn)
            .map(|race| RacePlanner::plan(race, &self.config.races));
        scheduled || self.goal_fans_due()
            || plan.is_some_and(|p| p.enter_race)
    }

    pub(super) fn outing_slot(&self) -> i32 {
        let uaf_ryoka = self.game.scenario == ScenarioKind::Uaf
            && self.uaf_has_ryoka
            && self.flow_input.turn_options.iter().any(|o| o.train == 7);
        if uaf_ryoka { 7 } else { 8 }
    }

}


impl RunResults {
    pub(crate) fn turn_priority(&self, ctx: &ScenarioContext<'_>) -> Option<ActionIntent> {
        if !matches!(
            ctx.screen.scene,
            SceneId::CultivationLobby | SceneId::Training
        ) {
            return None;
        }
        if ctx.awaiting_receipt {
            return Some(wait("await consumable receipt"));
        }
        let action = match ctx.turn_owner()? {
            TurnOwner::Tournament => return ctx.tournament_entry().map(|open| tap(open, "open uaf tournament")),
            TurnOwner::GoalRace | TurnOwner::PlannedRace => RuleAction::Race,
            TurnOwner::Infirmary => RuleAction::Infirmary,
        };
        Some(career_actions::rule_slot(ctx, action))
    }

}
