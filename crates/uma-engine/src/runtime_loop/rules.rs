use crate::{
    CommittedSnapshot, ObservedControls, ScenarioContext, committer::ObservedVitals,
    vision_career::VisionCareerTracker,
};
use uma_brain::RuleTurnInput;
use uma_core::{ScenarioKind, SceneId};
use uma_vision::ScreenSnapshot;

/// What the pages of this turn have shown so far, with the page on screen.
pub(super) fn bind_pre_sweep<'a>(
    ctx: &mut ScenarioContext<'a>,
    tracker: &VisionCareerTracker,
    controls: &'a ObservedControls,
    vitals: ObservedVitals,
) {
    let read = tracker.turn_bundle(ctx.game).map(|_| tracker.build_rule_turn());
    ctx.rule_turn = live_rule_turn(ctx.game, ctx.screen, controls, read.as_ref(), vitals);
    ctx.race_turn = controls
        .race_turn
        .as_ref()
        .filter(|r| Some(r.turn) == ctx.rule_turn.turn);
}

pub(super) fn bind_turn<'a>(
    ctx: &mut ScenarioContext<'a>,
    tracker: &VisionCareerTracker,
    controls: &'a ObservedControls,
    vitals: ObservedVitals,
    catalog: Option<&uma_brain::GameCatalog>,
) {
    let mandatory = ctx.rule_turn.mandatory_race == Some(true);
    bind_pre_sweep(ctx, tracker, controls, vitals);
    if mandatory {
        ctx.rule_turn.mandatory_race = Some(true);
    }
    ctx.uaf.clone_from(&controls.uaf);
    bind_alarm_page(ctx, controls);
    ctx.infirmary_button = controls.infirmary_button;
    ctx.skill_list.open = controls.skill_open;
    crate::vision_skill_shop::bind_skill_evolution(ctx, controls, catalog);
}

pub(crate) fn bind_alarm_page(ctx: &mut ScenarioContext<'_>, controls: &ObservedControls) {
    let game = ctx.game;
    ctx.alarm.clone_from(&controls.alarm);
    if let Some(turn) = game.valid_turn().filter(|_| game.fresh) {
        let finals = uma_brain::race_planner::is_finals_turn(game.scenario, turn);
        ctx.alarm.finals.get_or_insert(finals);
        ctx.alarm.stage = ctx.alarm.stage.or_else(|| uma_brain::race_planner::alarm_stage(game.scenario, turn));
    }
    ctx.alarm_button = controls.alarm_button;
}

pub(crate) fn bind_alarm_history(
    ctx: &mut ScenarioContext<'_>, rt: &crate::runtime_parity::state::RuntimeController,
) {
    let tracker = &rt.vision_tracker;
    ctx.alarm_prompt_consumed = tracker.alarm_prompt_consumed;
    ctx.vision_alarms_used = tracker.verified_alarms_used_in_run();
    ctx.free_alarms_used = tracker.free_alarms_in_run;
    if let Some(turn) = ctx.game.valid_turn() {
        ctx.alarm.used_this_race = tracker.verified_alarms_used_for_turn(turn);
        ctx.alarm_declined_this_turn = tracker.is_alarm_declined(turn);
        ctx.alarm.grade = rt.vision_race.entered_grade(ctx.game, rt.catalog.as_deref());
    }
}

pub(super) fn live_rule_turn(
    game: &CommittedSnapshot,
    screen: &ScreenSnapshot,
    controls: &ObservedControls,
    vision_persisted: Option<&RuleTurnInput>,
    vitals: ObservedVitals,
) -> RuleTurnInput {
    let day = game.turn;
    if !game.fresh
        || !screen.stable
        || screen.scene == SceneId::Unknown
        || !(1..=game.max_turn).contains(&day)
    {
        return RuleTurnInput::default();
    }

    let hud = controls.hud_turn.as_ref();
    let training_preview = screen.scene == SceneId::Training;
    let visual = ObservedVitals {
        stats: std::array::from_fn(|i| hud.and_then(|h| h.five_status[i])),
        vitality: if training_preview {
            None
        } else {
            hud.and_then(|h| h.vital_pct)
                .filter(|v| (0.0..=100.0).contains(v))
                .map(|v| v.round() as u8)
        },
        mood: hud.and_then(|h| h.mood),
        illness: controls.illness,
    };
    let (primary, fallback) = (vitals, visual);
    let goal_race = controls.goal_race
        || controls
            .race_turn
            .as_ref()
            .is_some_and(|r| r.turn == day && r.is_goal_race_turn);
    RuleTurnInput {
        fresh: true,
        turn: Some(day),
        stats: std::array::from_fn(|i| {
            primary.stats[i]
                .or_else(|| vision_persisted?.stats[i])
                .or(fallback.stats[i])
        }),
        vitality: primary
            .vitality
            .or_else(|| vision_persisted?.vitality)
            .or(fallback.vitality),
        mood: primary
            .mood
            .or_else(|| vision_persisted?.mood)
            .or(fallback.mood),
        illness: primary
            .illness
            .or_else(|| vision_persisted?.illness)
            .or(fallback.illness),
        remaining_turns: Some(game.max_turn - day),
        mandatory_race: if goal_race {
            Some(true)
        } else {
            vision_persisted.map_or(Some(false), |p| p.mandatory_race)
        },
        restriction: if controls.restriction_conflict {
            None
        } else {
            controls.restriction.or_else(|| vision_persisted?.restriction)
        },
        trainings: std::array::from_fn(|i| {
            let visual = controls.trainings[i].as_ref();
            let cached_tile = vision_persisted.and_then(|p| p.trainings[i].as_ref());
            let mut tile = visual.or(cached_tile)?.clone();
            tile.failure_rate = visual.and_then(|t| t.failure_rate)
                .or_else(|| hud?.training_failure_pct[i])
                .or_else(|| cached_tile?.failure_rate);
            Some(tile)
        }),
    }
}

pub(crate) mod by_hand;
mod complete;
mod promise;
mod solve;
use solve::materialize_vision_solve;


mod observe;
pub(super) use observe::observe_and_propose_vision;

#[allow(clippy::too_many_arguments)]
pub(super) fn drive_vision_turn(
    solver: Option<&std::sync::Arc<uma_brain::UafSolver>>,
    runtime_views: &std::sync::RwLock<crate::runtime_parity::state::RuntimeViews>,
    rt: &mut crate::runtime_parity::state::RuntimeController,
    ctx: &mut ScenarioContext<'_>,
    controls: &ObservedControls,
    frame: &uma_core::Frame,
    mapper: &uma_core::ViewportMapper,
    now_ms: u64,
) -> Option<(uma_core::ActionIntent, crate::StallReport)> {
    // The settled chevron has no turn, race registration or settlement semantics.
    if ctx.screen.scene == SceneId::CareerPlayback { return None; }
    let g = ctx.game;
    if ctx.screen.stable && ctx.screen.scene == SceneId::Training
        && rt.vision_tracker.turn_bundle(g).and_then(|b| b.restriction).or(controls.restriction).is_none()
        && g.fresh && g.input_lease == uma_core::InputLease::Auto && !ctx.awaiting_receipt && !ctx.downloading
    {
        let wait = crate::scenarios::wait("await training restriction observation");
        return Some(guard_navigation(rt, ctx, frame, now_ms, wait));
    }

    if ctx.screen.stable
        && !matches!(ctx.screen.scene, SceneId::CultivationLobby | SceneId::Training)
        && !rt.vision_tracker.uaf.overview_peek_active
    {
        rt.vision_sweeper.reset();
    }
    ctx.outing.clone_from(&controls.outing);
    if matches!(controls.veteran_screen, Some(uma_vision::ObservedVeteranScreen::FullModal { .. })) {
        let stall = rt.router.evaluate_watchdog(now_ms, ctx.screen.scene, ctx.downloading);
        return Some((crate::scenarios::stop(crate::SessionRunStatus::VETERAN_ROSTER_FULL), stall));
    }
    if ctx.screen.stable && g.fresh && g.input_lease == uma_core::InputLease::Auto && !ctx.downloading {
        rt.note_skills_by_hand(ctx, controls);
        let catalog = rt.catalog.as_deref();
        rt.vision_race.bind_dated_aptitudes(ctx, &rt.aptitudes, catalog);
        if let Some(result) = rt.vision_race.bind_live(ctx, controls) {
            rt.vision_tracker.uaf.history.record_race(result);
        }
        rt.vision_race.bind_goals(ctx, controls, &rt.aptitudes, &rt.vision_tracker, catalog);
        ctx.bind_turn_priorities(controls, catalog, rt.vision_tracker.known_fans);
        if let Some(intent) = ctx.skill_visit_intent(&mut rt.pre_race_visits) {
            return Some(guard_navigation(rt, ctx, frame, now_ms, intent));
        }
        if let Some(intent) = by_hand::leave_shop(ctx, controls) {
            return Some(guard_navigation(rt, ctx, frame, now_ms, intent));
        }
        if ctx.skill_visit_has_no_wishes() {
            let note = Some(crate::vision_skill_shop::nothing_configured());
            let mut views = runtime_views.write().expect("runtime views poisoned");
            if views.latest_skill_plan != note {
                views.latest_skill_plan = note;
            }
        }
        if let Some(action) = complete::uaf(solver, runtime_views, rt, ctx, controls, now_ms)
        {
            return Some(guard_navigation(rt, ctx, frame, now_ms, action));
        }
    }
    let mut shop_track_ctx = crate::vision_skill_shop::ShopContext::for_live_runtime(
        rt.skill_models.as_ref(),
    );
    shop_track_ctx.visit_phase = rt.vision_skill_shop.visit_phase();
    shop_track_ctx.factor_targets = ctx.config.factor_targets.clone();
    shop_track_ctx.observed_trainee_id = rt
        .vision_tracker
        .uma_id
        .and_then(|id| u32::try_from(id).ok());
    let shop_res = {
        let crate::runtime_parity::state::RuntimeController {
            vision_skill_shop,
            router,
            aptitudes,
            aptitude_peek_gate,
            catalog,
            ..
        } = rt;
        vision_skill_shop.drive_with_aptitudes(
            frame,
            mapper,
            g,
            router,
            ctx,
            controls,
            catalog.as_deref(),
            shop_track_ctx,
            now_ms,
            aptitudes,
            aptitude_peek_gate,
            controls.trainee_status.as_ref(),
        )
    };
    if let Some(summary) = rt.vision_skill_shop.take_latest_plan_summary() {
        runtime_views.write().expect("runtime views poisoned").latest_skill_plan = Some(summary);
    }
    let catalog = rt.catalog.as_deref();
    // The router names the stop the player has set for this page.
    let factor_res = if shop_res.is_none() && crate::scenarios::PrepFlow::stop_reason(ctx.screen.scene, &ctx.config.prep).is_none() {
        rt.vision_factor_carousel.drive(&mut rt.router, ctx, controls, catalog, now_ms)
    } else {
        None
    };
    if let Some(choice) = rt.vision_factor_carousel.take_choice() {
        runtime_views.write().expect("runtime views poisoned").latest_factor_choice = Some(choice);
    }
    if let Some(res) = shop_res
        .or(factor_res)
        .or_else(|| rt.vision_race.drive(frame, mapper, &mut rt.router, ctx, controls, catalog, now_ms))
    {
        return Some(res);
    }
    None
}


fn guard_navigation(
    rt: &mut crate::runtime_parity::state::RuntimeController,
    ctx: &ScenarioContext<'_>,
    frame: &uma_core::Frame,
    now_ms: u64,
    intent: uma_core::ActionIntent,
) -> (uma_core::ActionIntent, crate::StallReport) {
    use uma_core::ActionIntent;
    let stall = rt.router.evaluate_watchdog(now_ms, ctx.screen.scene, ctx.downloading);
    let guarded = match &intent {
        ActionIntent::Stop { .. } => intent,
        _ if stall.level == crate::StallLevel::Critical => ActionIntent::Stop { reason: stall.reason.clone() },
        ActionIntent::Tap { x, y, reason }
            if !reason.starts_with("preview training slot ")
                && rt.router.is_recent_nav_tap_with_frame(
                    ctx.screen.scene, ctx.scene_subpage, *x, *y, now_ms, Some(frame),
                ) => ActionIntent::Wait { ms: 0, reason: "await navigation transition".into() },
        _ => intent,
    };
    (guarded, stall)
}

#[cfg(test)]
#[path = "rules_tests.rs"]
mod tests;
