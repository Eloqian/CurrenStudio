use uma_brain::{RacePlanner, RuleAction};
use uma_core::{ActionIntent, ConsumableKind, SceneId};

use super::alarm_policy::{AlarmEvalInput, AlarmVerdict as V, AlarmWaitReason, evaluate_alarm};
use super::{ScenarioContext, navigate, spend, stop, tap, wait};
use crate::flow::{Point, TurnOption};

pub(crate) fn rule_slot(ctx: &ScenarioContext<'_>, action: RuleAction) -> ActionIntent {
    let lobby_only = matches!(
        action,
        RuleAction::Rest | RuleAction::Outing | RuleAction::Race | RuleAction::Infirmary
    );
    let slot = match action {
        RuleAction::Training(index) => i32::from(index),
        RuleAction::Rest => 6,
        RuleAction::Outing => ctx.outing_slot(),
        RuleAction::Race => 9,
        RuleAction::Infirmary => {
            if let Some(p) = ctx.infirmary_button {
                return tap(p, "visit infirmary");
            }
            if ctx.screen.scene == SceneId::Training {
                return navigate(ctx.flow_input.dismiss_notice, "return to lobby for action");
            }
            return wait("await observed control");
        }
        RuleAction::Wait => return wait("await rule observation"),
    };
    let option = ctx.flow_input.turn_options.iter().find(|o| o.train == slot);
    if option.is_none() {
        if lobby_only && ctx.screen.scene == SceneId::Training {
            return navigate(ctx.flow_input.dismiss_notice, "return to lobby for action");
        }
        if matches!(action, RuleAction::Training(_))
            && ctx.screen.scene == SceneId::CultivationLobby
            && let Some(entry) = ctx.flow_input.training_entry
        {
            return tap(entry, "enter training for action");
        }
    }
    turn_action(ctx, option)
}

pub(crate) fn turn_action(ctx: &ScenarioContext<'_>, option: Option<&TurnOption>) -> ActionIntent {
    let Some(option) = option else {
        return wait("await observed turn option");
    };
    let kind = if ctx.screen.scene == SceneId::Training && (0..=5).contains(&option.train) {
        match ctx.flow_input.selected_training {
            None => return wait("await selected training slot"),
            Some(selected) => (selected == option.train).then_some(ConsumableKind::CommitTraining),
        }
    } else {
        option.consumes
    };
    match kind {
        Some(kind) => spend(
            option.target,
            kind,
            format!("turn-{}-action-{}", ctx.game.turn, option.train),
        ),
        None => tap(option.target, "select turn option"),
    }
}

pub(super) fn event_choice(ctx: &ScenarioContext<'_>) -> ActionIntent {
    // Without the title even a fixed answer would pass over the choice for this event.
    if ctx.event_title_due {
        return wait("await event title");
    }
    let choice = ctx
        .event_decision
        .filter(|d| d.known)
        .and_then(|d| d.select_index);
    if let Some((_, p)) = ctx
        .flow_input
        .choice_buttons
        .iter()
        .find(|(id, _)| Some(*id) == choice)
    {
        return tap(*p, "select event option");
    }
    if ctx.config.events.pause_on_unknown {
        return stop("event choice unknown");
    }
    match ctx.flow_input.choice_buttons.iter().min_by_key(|(id, _)| *id) {
        Some((_, p)) => tap(*p, "select fallback event option 0"),
        None => wait("await observed event buttons"),
    }
}

/// Only a verified, free entry may proceed from a selected race.
pub(crate) fn register_race(
    race_id: Option<u32>,
    target: Option<Point>,
    paid_race: Option<bool>,
    reason: &str,
) -> ActionIntent {
    if race_id.is_none() {
        return wait("await verified race identity");
    }
    match (target, paid_race) {
        (Some(p), Some(false)) => tap(p, reason),
        (_, Some(true)) => stop("paid_prompt"),
        _ => wait("await race entry and price"),
    }
}

pub(crate) fn race_entry(ctx: &ScenarioContext<'_>) -> ActionIntent {
    let input = &ctx.flow_input;
    let Some(race) = ctx.race_turn else {
        return register_race(ctx.selected_race_id, input.continue_button, input.paid_race, "enter race");
    };
    let plan = ctx.dated_race_plan.clone()
        .unwrap_or_else(|| RacePlanner::plan(race, &ctx.config.races));
    let Some(id) = plan.race_id else {
        return wait(&plan.reason);
    };
    let target = race
        .available_races
        .iter()
        .find(|r| r.race_id == id)
        .and_then(|r| r.target);
    if ctx.selected_race_id != Some(id) {
        return match (target, ctx.flow_input.paid_race) {
            (Some(p), Some(_)) => tap(p, "select planned race"),
            _ => wait("await planned race entry and price"),
        };
    }
    register_race(Some(id), input.continue_button.or(target), input.paid_race, "enter planned race")
}

fn alarm_input<'a>(ctx: &'a ScenarioContext<'_>) -> AlarmEvalInput<'a> {
    let purchase = ctx.screen.scene == SceneId::AlarmPrompt && ctx.alarm.purchase_prompt;
    AlarmEvalInput {
        scenario: ctx.game.scenario,
        turn: ctx.game.valid_turn(),
        stage: ctx.alarm.stage,
        finals: ctx.alarm.finals,
        grade: ctx.alarm.grade,
        free_daily_available: ctx.alarm.free_daily_available,
        alarms_used_in_run: ctx.vision_alarms_used
            .max(ctx.alarm.used_in_run)
            .max(ctx.race_turn.map(|race| race.alarms_used)),
        free_alarms_in_run: ctx.free_alarms_used,
        alarms_used_this_race: ctx.alarm.used_this_race,
        has_stock_button: !purchase && ctx.alarm_button.is_some(),
        has_carrot_purchase: purchase,
        races_cfg: &ctx.config.races,
        date_cfg: &ctx.config.parity.alarm_date_policy,
    }
}

pub(crate) fn alarm_verdict(ctx: &ScenarioContext<'_>) -> V {
    evaluate_alarm(&alarm_input(ctx))
}

pub(crate) fn alarm(ctx: &ScenarioContext<'_>) -> ActionIntent {
    if ctx.awaiting_receipt {
        return wait("await consumable receipt");
    }
    let input = alarm_input(ctx);
    if input.has_carrot_purchase {
        return ctx.alarm.cancel_button.map_or_else(
            || stop("paid_prompt"),
            |p| tap(p, "cancel alarm purchase"),
        );
    }
    // Declining works on a page that shows no date.
    let turn = input.turn.unwrap_or_default();
    // The receipt compares the count this page prints. The one kept in memory can be higher,
    // after a clock that was counted without being seen taken.
    let printed = ctx.alarm.used_in_run.or(input.alarms_used_in_run);
    match (evaluate_alarm(&input), ctx.alarm_button, printed) {
        (v, _, _) if ctx.alarm_prompt_consumed && v.allows_retry() => wait("await alarm replay transition"),
        (V::UseFree, Some(p), _) => {
            spend(p, ConsumableKind::UseAlarmClock, format!("free-alarm-{turn}"))
        }
        (V::UseStock, Some(p), Some(before)) => {
            spend(p, ConsumableKind::UseAlarmClock, format!("alarm-{turn}-{before}"))
        }
        (V::Wait(reason), _, _) => wait(reason.message()),
        (V::Deny(_), _, _) => match ctx.flow_input.continue_button {
            Some(p) => tap(p, "continue without alarm"),
            None if ctx.alarm_declined_this_turn => wait("await alarm dismissal transition"),
            None => wait("await alarm give-up button"),
        },
        _ => wait("await alarm button"),
    }
}

pub(crate) fn race_result(ctx: &ScenarioContext<'_>) -> ActionIntent {
    if ctx.scene_subpage == Some(0xF001) {
        return navigate(ctx.flow_input.continue_button, super::RETURN_HOME_AFTER_CAREER);
    }
    if let Some(retry_btn) = ctx.alarm_button
        && !ctx.alarm_declined_this_turn
    {
        match evaluate_alarm(&alarm_input(ctx)) {
            // The page behind the button prints how many clocks are left in this career.
            V::UseFree | V::UseStock | V::Wait(AlarmWaitReason::AwaitUsageCount) => {
                return tap(retry_btn, "open alarm retry from standings");
            }
            V::Wait(reason) => return wait(reason.message()),
            V::Deny(_) => {}
        }
    }
    navigate(ctx.flow_input.continue_button, "continue")
}

#[derive(Debug, Clone, Default)]
pub struct AlarmControls {
    pub finals: Option<bool>,
    pub stage: Option<uma_core::AlarmStage>,
    /// Grade code used by RaceScheduleConfig::mant_alarm_grades.
    pub grade: Option<uma_brain::RaceGrade>,
    /// Counted by this program. No page prints it.
    pub used_this_race: Option<u8>,
    pub used_in_run: Option<u8>,
    /// An alarm purchase modal, including one without a readable price or cancel button.
    pub purchase_prompt: bool,
    pub cancel_button: Option<Point>,
    pub free_daily_available: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime_tests::{proposal, screen};
    use crate::StateCommitter;
    use uma_core::{AppConfig, ScenarioKind, StateSource};

    #[test]
    fn alarm_respects_free_daily_bypass_and_standings_retry() {
        let mut p = proposal("uaf");
        p.scenario = ScenarioKind::Uaf;
        p.source = StateSource::Vision;
        let game = StateCommitter::new("test", StateSource::Vision).commit(p).unwrap();
        let mut cfg = AppConfig::default();
        cfg.parity.alarm_date_policy.enabled = true;
        cfg.races.max_alarms_per_run = 0;

        let alarm_s = screen(SceneId::AlarmPrompt);
        let mut ctx = ScenarioContext::new(&game, &alarm_s, &cfg, 0);
        ctx.alarm_button = Some((500, 900));
        ctx.awaiting_receipt = true;
        assert_eq!(alarm(&ctx), wait("await consumable receipt"));
        ctx.awaiting_receipt = false;
        ctx.alarm.free_daily_available = true;
        assert_eq!(alarm(&ctx), spend((500, 900), ConsumableKind::UseAlarmClock, format!("free-alarm-{}", game.turn)));

        let mut dec_ctx = ScenarioContext::new(&game, &alarm_s, &cfg, 0);
        dec_ctx.alarm.used_in_run = Some(3);
        dec_ctx.vision_alarms_used = Some(0);
        assert_eq!(alarm(&dec_ctx), wait("await alarm give-up button"));
        dec_ctx.alarm_declined_this_turn = true;
        assert_eq!(alarm(&dec_ctx), wait("await alarm dismissal transition"));

        cfg.races.max_alarms_per_run = 3;
        let res_s = screen(SceneId::RaceResult);
        let mut ctx2 = ScenarioContext::new(&game, &res_s, &cfg, 0);
        ctx2.alarm_button = Some((200, 1170));
        ctx2.flow_input.continue_button = Some((500, 1170));
        assert_eq!(race_result(&ctx2), tap((200, 1170), "open alarm retry from standings"));
        ctx2.vision_alarms_used = Some(0);
        assert_eq!(race_result(&ctx2), tap((200, 1170), "open alarm retry from standings"));
        ctx2.alarm_declined_this_turn = true;
        assert_eq!(race_result(&ctx2), tap((500, 1170), "continue"));
    }
}
