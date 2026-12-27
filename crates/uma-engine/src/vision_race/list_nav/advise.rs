//! What today's list is searched for, and what a player is told about it.
use super::*;

pub(crate) struct GoalRaceRow {
    pub name: String,
    pub selected: bool,
}

impl VisionRaceController {
    /// What today's list is searched for.
    pub(super) fn priorities<'a>(
        &'a self,
        ctx: &ScenarioContext<'_>,
        list: &ObservedRaceList,
        first_today: Option<u32>,
        catalog: Option<&'a GameCatalog>,
    ) -> OfferContext<'a> {
        OfferContext {
            dated_target: first_today.and_then(|id| catalog?.race_by_id(id)),
            dated_aptitudes: ctx.dated_race_aptitudes,
            current_fans: self.list.current_fans,
            fan_goal: self.goal_fans_due || (list.goal_fans_remaining.is_none() && ctx.goal_fans_due()),
            first_win: self.first_win.outstanding(&ctx.game.identity) == Some(true),
            objective: self.objective.as_ref(),
            follow_reservations: self.follow_reservations,
        }
    }

    /// The race of a goal on its day. Every other race is up to the player.
    pub(crate) fn goal_race_on(
        &mut self, ctx: &ScenarioContext<'_>, list: &ObservedRaceList, catalog: Option<&GameCatalog>,
    ) -> Result<Option<GoalRaceRow>, &'static str> {
        let turn = ctx.game.valid_turn().ok_or("turn_date")?;
        if list.is_race_day || list.cards.iter().any(|c| c.is_goal) {
            let mut goals = list.cards.iter().filter(|c| c.is_goal || list.cards.len() == 1);
            let card = goals.next().filter(|_| goals.next().is_none()).ok_or("race_list_unread")?;
            let name = catalog.and_then(|db| db.race_by_id(match_card_to_catalog(card, turn, db)?))
                .map_or_else(|| card.name_ocr.clone(), |race| race.name.clone());
            return Ok(Some(GoalRaceRow { name, selected: card.is_selected }));
        }
        if self.scope.as_ref().is_none_or(|scope| !scope.matches(ctx.game)) {
            self.list = ListNav::default();
            self.scope = Some(RaceScope::from(ctx.game));
        }
        // The lobby counts on them for the rest of the turn.
        self.list.current_fans = list.current_fans.or(self.list.current_fans);
        Ok(None)
    }
}
