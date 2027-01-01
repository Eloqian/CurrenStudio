//! Every page besides the trainings on which the player decides something.
use super::advice::{FollowAdvice, FollowKind as Kind, step};
use super::*;
use crate::scenarios::{ScenarioContext, alarm_policy::AlarmVerdict, career_actions, turn_priority::TurnOwner, uaf};
use uma_brain::race_planner::GoalRace;
use uma_core::ActionIntent;
use uma_vision::ScreenSnapshot;

/// What the game leaves on a day without a choice, and why.
pub(super) type Owner = (Kind, &'static str);

#[derive(Default)]
pub(super) struct TurnReading {
    pub owner: Option<Owner>,
    /// The goal that is running out of days. The player decides, so it never owns the turn.
    pub goal_due: Option<GoalDue>,
    /// She has a bad condition and the infirmary takes her. The player decides here too.
    pub infirmary: bool,
}

/// The rules that come before the trainings, on the page the automatic career reads them from.
pub(super) fn read_turn(
    rt: &mut RuntimeController, game: &CommittedSnapshot, scene: SceneId, controls: &ObservedControls, cfg: &AppConfig,
) -> TurnReading {
    let catalog = rt.catalog.clone();
    let catalog = catalog.as_deref();
    let screen = settled(scene);
    let mut ctx = ScenarioContext::new(game, &screen, cfg, 0);
    ctx.planned_race_turns = uma_brain::resolve_planned_race_turns(&cfg.races, game.scenario, catalog);
    ctx.goal_fan_urgency = controls.goal_fan_urgency;
    ctx.race_turn = controls.race_turn.as_ref().filter(|race| race.turn == game.turn);
    ctx.rule_turn.remaining_turns = game.max_turn.checked_sub(game.turn);
    if let Some(b) = rt.vision_tracker.bundle.as_ref().filter(|b| b.turn == game.turn && b.run_id == game.identity.run_id) {
        ctx.rule_turn.mandatory_race = b.mandatory_race;
        ctx.rule_turn.illness = b.illness;
    }
    rt.vision_race.bind_dated_aptitudes(&mut ctx, &rt.aptitudes, catalog);
    if let Some(result) = rt.vision_race.bind_live(&mut ctx, controls) {
        rt.vision_tracker.uaf.history.record_race(result);
    }
    rt.vision_race.bind_goals(&mut ctx, controls, &rt.aptitudes, &rt.vision_tracker, catalog);
    ctx.bind_turn_priorities(controls, catalog, rt.vision_tracker.known_fans);
    if !matches!(scene, SceneId::CultivationLobby | SceneId::Training) {
        return TurnReading::default();
    }
    // The race list no longer shows what the lobby decided.
    rt.vision_race.sync_turn(&ctx);
    let first_win = rt.vision_race.first_win.outstanding(&game.identity) == Some(true);
    let goal_due = if !ctx.optional_race() {
        None
    } else if first_win {
        Some(GoalDue::FirstWin)
    } else if ctx.goal_judged && ctx.goal_race.is_none() {
        None
    } else if ctx.goal_race != Some(GoalRace::Places) {
        Some(GoalDue::Fans)
    } else {
        // Without her fans nobody knows which of the days are open to her.
        (rt.vision_tracker.known_fans.is_some() || ctx.goal_places_short).then_some(GoalDue::Places)
    };
    ctx.skipped_optional_race_turn = true;
    let owner = match ctx.turn_owner() {
        Some(TurnOwner::GoalRace) => Some((Kind::Race, "goal_race")),
        Some(TurnOwner::Tournament) => Some((Kind::Tournament, "tournament")),
        Some(TurnOwner::PlannedRace | TurnOwner::Infirmary) | None => None,
    };
    let free = owner.is_none();
    TurnReading { owner, goal_due: goal_due.filter(|_| free), infirmary: free && ctx.rule_turn.illness == Some(true) }
}

fn settled(scene: SceneId) -> ScreenSnapshot {
    ScreenSnapshot { scene, frame_id: 0, confidence: 1., stable: true }
}

/// Every other page stays without advice, among them the skill shop, the evolutions and the factors.
#[allow(clippy::too_many_arguments)]
pub(super) fn observe(
    game: &CommittedSnapshot,
    scene: SceneId,
    controls: &ObservedControls,
    cfg: &AppConfig,
    rt: &mut RuntimeController,
    status: &mut FollowStatus,
    race_day: bool,
    advised_outing: Option<FollowAdvice>,
) {
    let catalog = rt.catalog.clone();
    let catalog = catalog.as_deref();
    let screen = settled(scene);
    let mut ctx = ScenarioContext::new(game, &screen, cfg, 0);
    ctx.flow_input = controls.as_flow_input();
    ctx.style_aptitudes = rt.aptitudes.project_style_aptitudes();
    let result = match scene {
        SceneId::EventChoice => {
            event(game, controls, cfg, rt, status);
            Ok(())
        }
        SceneId::Outing => {
            ctx.outing.clone_from(&controls.outing);
            ctx.uaf_guests = crate::vision_uaf_state::guests(&rt.vision_tracker.deck_slots, rt.card_db.as_ref());
            outing(&ctx, status, advised_outing);
            Ok(())
        }
        SceneId::RaceEntry => {
            rt.vision_race.bind_dated_aptitudes(&mut ctx, &rt.aptitudes, catalog);
            race_entry(&mut ctx, controls, catalog, rt, status, race_day)
        }
        SceneId::RaceResult | SceneId::AlarmPrompt => {
            crate::runtime_loop::bind_alarm_page(&mut ctx, controls);
            crate::runtime_loop::bind_alarm_history(&mut ctx, rt);
            retry(&ctx, status)
        }
        _ => return,
    };
    if let Err(reason) = result {
        status.missing.push(FollowMissing::new(reason, None, true));
    }
    // These pages do not wait for the values of the trainings.
    status.phase = if status.advice.is_some() || status.event.is_some() {
        FollowPhase::Ready
    } else if scene == SceneId::EventChoice || status.missing.iter().any(|m| m.blocking) {
        FollowPhase::Collecting
    } else {
        FollowPhase::Waiting
    };
    status.turn = game.valid_turn();
}

/// Which event this is, and which of its answers the rows on screen are.
fn event(
    game: &CommittedSnapshot, controls: &ObservedControls, cfg: &AppConfig, rt: &RuntimeController, status: &mut FollowStatus,
) {
    // The title and the answers slide in and fade out. The page is complete once every row is
    // found. How well its text was read does not change which row it is.
    let Some(name) = controls.event_title_ocr.as_deref().map(str::trim).filter(|title| !title.is_empty()) else { return };
    let Some(rows) = controls.event_row_count.filter(|&rows| rows > 0 && rows == controls.choice_texts.len()) else { return };
    let catalog = rt.catalog.as_deref();
    let mut named = catalog.map_or_else(Vec::new, |catalog| catalog.find_events_of(controls.event_owner, name));
    named.retain(|event| event.choices.len() == rows);
    // The advisor tells events of the same name apart by the trainee.
    let found = crate::runtime_loop::pre_career::observed_event_decision(
        game, SceneId::EventChoice, controls, catalog, &rt.vision_tracker, cfg,
    ).and_then(|decision| catalog?.event_by_id(decision.matched_event_id?))
        .or_else(|| same_effects(&named));
    let answers = found.map_or(&[][..], |event| &event.choices);
    let options = controls.choice_texts.iter().enumerate().map(|(row, label)| {
        let same = |answer: &Vec<uma_brain::CatalogEventChoice>| answer.iter().any(|choice| choice.option.trim() == label.trim());
        FollowEventOption {
            label: label.clone(),
            answer: if answers.len() == rows { Some(row) } else { answers.iter().position(same) },
        }
    }).collect();
    if found.is_none() && !named.is_empty() && rt.vision_tracker.uma_id.is_none() {
        // The effects are on record, but every trainee has her own.
        status.missing.push(FollowMissing::new("trainee_identity", None, true));
    }
    status.event = Some(FollowEvent {
        id: found.map(|event| event.id), name: found.map_or_else(|| name.into(), |event| event.name.clone()), options,
    });
}

/// Events of one name count as one while all their answers do the same.
fn same_effects<'a>(events: &[&'a uma_brain::CatalogEvent]) -> Option<&'a uma_brain::CatalogEvent> {
    let effects = |event: &uma_brain::CatalogEvent| event.choices.iter().flatten()
        .map(|choice| (choice.success_outcome(), choice.failure.clone())).collect::<Vec<_>>();
    let (first, rest) = events.split_first()?;
    rest.iter().all(|other| effects(other) == effects(first)).then_some(*first)
}

/// The list opens only when somebody can come along. Often it is only opened to see how far the
/// friend is, and a tap on anybody there spends the turn.
fn outing(ctx: &ScenarioContext<'_>, status: &mut FollowStatus, advised: Option<FollowAdvice>) {
    let Some(mut advice) = advised else {
        status.next = step("close_page", None);
        return;
    };
    let ActionIntent::Tap { reason, .. } = uaf::select_outing(ctx) else { return };
    advice.kind = if reason == uaf::PICK_TRAINEE { Kind::OutingAlone } else { Kind::OutingFriend };
    status.advice = Some(advice);
}

fn race_entry(
    ctx: &mut ScenarioContext<'_>, controls: &ObservedControls, catalog: Option<&uma_brain::GameCatalog>,
    rt: &mut RuntimeController, status: &mut FollowStatus, race_day: bool,
) -> Result<(), &'static str> {
    if controls.race.confirmation.is_some() {
        if race_day {
            status.advice = Some(FollowAdvice::new(Kind::Race));
            status.next = step("confirm_race", None);
        }
        return Ok(());
    }
    if let Some(paddock) = &controls.paddock {
        if let Some(style) = rt.vision_race.advised_style(ctx, paddock) {
            let mut advice = FollowAdvice::new(Kind::Style);
            advice.label = Some(style.into());
            status.advice = Some(advice);
        }
        return Ok(());
    }
    let Some(list) = controls.race_list.as_ref() else { return Ok(()) };
    if let Some((id, grade)) = super::played::selected_race(controls, ctx.game.turn, catalog) {
        rt.vision_race.restore_entered_race(ctx.game, id, grade);
        rt.vision_tracker.note_race_registered(ctx.game.turn);
    }
    let Some(goal) = rt.vision_race.goal_race_on(ctx, list, catalog)? else { return Ok(()) };
    let mut advice = FollowAdvice::new(Kind::Race).because("goal_race", None);
    advice.label = Some(goal.name);
    status.advice = Some(advice);
    status.next = step(if goal.selected { "enter_race" } else { "select_race" }, None);
    Ok(())
}

fn retry(ctx: &ScenarioContext<'_>, status: &mut FollowStatus) -> Result<(), &'static str> {
    if ctx.alarm_button.is_none() && ctx.screen.scene == SceneId::RaceResult {
        return Ok(());
    }
    let advice = match career_actions::alarm_verdict(ctx) {
        AlarmVerdict::UseFree => FollowAdvice::new(Kind::Retry).because("free_retry", None),
        // The page behind the button says whether this one is free.
        AlarmVerdict::UseStock if ctx.screen.scene == SceneId::RaceResult => {
            status.next = step("open_retry", None);
            FollowAdvice::new(Kind::Retry)
        }
        AlarmVerdict::UseStock => FollowAdvice::new(Kind::Retry).because("stored_clock", None),
        AlarmVerdict::Deny(code) => FollowAdvice::new(Kind::GiveUp).because(code, None),
        // The count is printed on the page behind the button.
        AlarmVerdict::Wait(crate::scenarios::alarm_policy::AlarmWaitReason::AwaitUsageCount)
            if ctx.screen.scene == SceneId::RaceResult =>
        {
            status.next = step("open_retry", None);
            return Err("retry_count");
        }
        AlarmVerdict::Wait(_) => return Err("retry_count"),
    };
    status.advice = Some(advice);
    Ok(())
}

#[cfg(test)]
#[path = "pages_tests.rs"]
mod tests;
