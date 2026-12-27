use super::*;
use crate::{
    CommittedSnapshot, ObservedControls, StateCommitter,
    flow::TurnOption,
    runtime_tests::{proposal, screen},
};
use uma_core::{AppConfig, SkillBuyRule, SkillPrefConfig, StateSource};

fn game(scenario: ScenarioKind, turn: u16) -> CommittedSnapshot {
    let mut p = proposal("priority");
    p.scenario = scenario;
    p.turn = turn;
    p.max_turn = scenario.max_turn();
    StateCommitter::new("fixture", StateSource::Vision)
        .commit(p)
        .unwrap()
}

fn options() -> Vec<TurnOption> {
    [6, 8, 9]
        .into_iter()
        .map(|train| TurnOption {
            train,
            target: (train, 15),
            visual_score: None,
            consumes: None,
        })
        .collect()
}

fn priority(ctx: &ScenarioContext<'_>) -> Option<ActionIntent> {
    RunResults::default().turn_priority(ctx)
}

fn tapped(intent: Option<ActionIntent>, target: (i32, i32)) {
    assert!(
        matches!(intent, Some(ActionIntent::Tap { x, y, .. }) if (x, y) == target),
        "{intent:?}"
    );
}

#[test]
fn infirmary_checks_usable_control_camp_finals_and_turns_left() {
    let cfg = AppConfig::default();
    let lobby = screen(SceneId::CultivationLobby);
    let opts = options();
    for (scenario, turn, eligible) in [
        (ScenarioKind::Uaf, 73, true),
        (ScenarioKind::Uaf, 74, false),
        (ScenarioKind::Uaf, 37, false),
    ] {
        let g = game(scenario, turn);
        let mut ctx = ScenarioContext::new(&g, &lobby, &cfg, 0);
        ctx.rule_turn.illness = Some(true);
        ctx.rule_turn.remaining_turns = Some(g.max_turn - turn);
        assert!(priority(&ctx).is_none());
        ctx.bind_turn_priorities(
            &ObservedControls {
                infirmary_button: Some((3, 4)),
                ..Default::default()
            },
            None,
            None,
        );
        if eligible {
            tapped(priority(&ctx), (3, 4));
        } else {
            assert!(priority(&ctx).is_none());
        }
        ctx.rule_turn.mandatory_race = Some(true);
        ctx.flow_input.turn_options = &opts;
        tapped(priority(&ctx), (9, 15));
    }
}

#[test]
fn verified_tournament_opener_precedes_sweep_only_on_tournament_days() {
    let cfg = AppConfig::default();
    let lobby = screen(SceneId::CultivationLobby);
    let opts = options();
    let mut controls = ObservedControls::default();
    controls.uaf.tournament_open = Some((44, 55));
    for turn in [24, 36, 48, 60, 72, 23] {
        let g = game(ScenarioKind::Uaf, turn);
        let mut ctx = ScenarioContext::new(&g, &lobby, &cfg, 0);
        assert!(priority(&ctx).is_none());
        ctx.bind_turn_priorities(&controls, None, None);
        if turn == 23 {
            assert!(priority(&ctx).is_none());
        } else {
            tapped(priority(&ctx), (44, 55));
        }
        ctx.flow_input.turn_options = &opts;
        ctx.rule_turn.mandatory_race = Some(true);
        tapped(priority(&ctx), (9, 15));
    }
}

#[test]
fn catalog_and_fan_deficit_request_one_legal_inspection_without_offers() {
    let mut catalog = GameCatalog::default();
    catalog.set_races_for_test(vec![uma_brain::CatalogRaceCourse {
        id: 72,
        grade: "G1".into(),
        turns: vec![22],
        ..Default::default()
    }]);
    let lobby = screen(SceneId::CultivationLobby);
    let opts = options();
    for (turn, fans, expected) in [
        (23, None, true),
        (24, None, false),
        (24, Some(99), true),
        (24, Some(100), false),
        (8, Some(99), false),
    ] {
        let g = game(ScenarioKind::Uaf, turn);
        let mut cfg = AppConfig::default();
        cfg.races.enable_optional_g1 = fans.is_none();
        cfg.races.enable_fan_farming = fans.is_some();
        cfg.races.target_fans = 100;
        let mut ctx = ScenarioContext::new(&g, &lobby, &cfg, 0);
        ctx.flow_input.turn_options = &opts;
        ctx.bind_turn_priorities(&ObservedControls::default(), Some(&catalog), fans);
        if expected {
            tapped(priority(&ctx), (9, 15));
            ctx.skipped_optional_race_turn = true;
        }
        assert!(priority(&ctx).is_none());
    }
}

#[test]
fn fan_goal_uses_inclusive_window_and_nearby_calendar() {
    let g = game(ScenarioKind::Uaf, 23);
    let lobby = screen(SceneId::CultivationLobby);
    let mut cfg = AppConfig::default();
    cfg.races.goal_check_lead_turns = 6;
    let mut ctx = ScenarioContext::new(&g, &lobby, &cfg, 0);
    ctx.goal_fan_urgency = Some((6, 1200));
    assert!(ctx.optional_race());
    ctx.planned_race_turns = vec![25];
    assert!(!ctx.optional_race());
    ctx.goal_fan_urgency = Some((5, 1200));
    assert!(ctx.optional_race());
    ctx.goal_fan_urgency = Some((5, 0));
    assert!(!ctx.optional_race());
}

#[test]
fn pre_race_visits_require_observed_shop_and_restore_the_race_after_exit() {
    let skill_prefs = SkillPrefConfig {
        buy_timing: SkillBuyTiming::BeforeRaces, buy_rule: SkillBuyRule::BestValue, ..Default::default()
    };
    let mut cfg = AppConfig { skill_prefs, ..Default::default() };
    let without_points = cfg.clone();
    cfg.skill_prefs.pre_race_min_sp = Some(201);
    let lobby = screen(SceneId::CultivationLobby);
    let shop = screen(SceneId::SkillPurchase);
    let opts = options();
    let mut visits = PreRaceSkillVisits::default();
    let mut g = game(ScenarioKind::Uaf, 23);
    g.skill_pt = 201;
    let mut ctx = ScenarioContext::new(&g, &lobby, &cfg, 0);
    ctx.skill_list.open = Some((6, 7));
    ctx.planned_race_turns = vec![22];
    ctx.config = &without_points;
    assert!(ctx.skill_visit_intent(&mut visits).is_none());
    ctx.config = &cfg;
    tapped(ctx.skill_visit_intent(&mut visits), (6, 7));
    assert_eq!(visits.last_visit, None);
    ctx.screen = &shop;
    assert!(
        ctx.skill_visit_intent(&mut visits)
            .is_none()
    );
    assert_eq!(visits.last_visit, Some(23));
    let mut returned = ScenarioContext::new(&g, &lobby, &cfg, 0);
    returned.flow_input.turn_options = &opts;
    returned.skill_list.open = Some((6, 7));
    assert!(
        returned
            .skill_visit_intent(&mut visits)
            .is_none()
    );
    tapped(priority(&returned), (9, 15));
    for (turn, forced, sp, expected) in [
        (28, false, 201, false),
        (28, true, 201, true),
        (29, false, 200, false),
        (29, false, 201, true),
    ] {
        let mut g = game(ScenarioKind::Uaf, turn);
        g.skill_pt = sp;
        let mut ctx = ScenarioContext::new(&g, &lobby, &cfg, 0);
        ctx.rule_turn.mandatory_race = Some(forced);
        ctx.planned_race_turns = vec![turn - 1];
        ctx.skill_list.open = Some((6, 7));
        assert_eq!(
            ctx.skill_visit_intent(&mut visits)
                .is_some(),
            expected
        );
    }
}


#[test]
fn a_visit_after_each_inheritance_is_neither_repeated_nor_lost() {
    let mut cfg = AppConfig::default();
    cfg.skill_prefs.skill_priorities.insert(200012, 2);
    let lobby = screen(SceneId::CultivationLobby);
    // One career: the turn, what the lobby shows, and when the last visit ended.
    let opens = |turn, button: bool, points, last, prefs: &AppConfig| {
        let mut g = game(ScenarioKind::Uaf, turn);
        g.skill_pt = points;
        let mut ctx = ScenarioContext::new(&g, &lobby, prefs, 0);
        ctx.skill_list.open = button.then_some((6, 7));
        ctx.last_skill_visit = last;
        ctx.skill_visit_intent(&mut PreRaceSkillVisits::default()).is_some()
    };
    for (turn, button, last, expected) in [
        (30, true, None, false),
        (31, true, None, true),
        (31, false, None, false), // the lobby of a goal race
        (32, true, None, true),   // so the next one
        (31, true, Some(31), false), // a restart on the same turn
        (32, true, Some(31), false),
        (54, true, Some(32), false),
        (55, true, Some(32), true),
        (55, true, Some(55), false),
        (72, true, Some(55), false),
        (31, true, Some(12), true), // a visit by hand before the inheritance
    ] {
        assert_eq!(opens(turn, button, 300, last, &cfg), expected, "turn {turn} after {last:?}");
    }
    assert!(!opens(31, true, 0, None, &cfg), "no points");
    cfg.skill_prefs.min_pt_to_buy = 400;
    assert!(!opens(31, true, 399, None, &cfg));
    assert!(opens(35, true, 400, None, &cfg), "as soon as there are enough points");
    let nothing = AppConfig::default();
    assert!(!opens(31, true, 300, None, &nothing), "nothing named, no visit");
    let mut best = AppConfig::default();
    best.skill_prefs.buy_rule = SkillBuyRule::BestValue;
    assert!(opens(31, true, 300, None, &best));
}

#[test]
fn a_race_day_goes_on_after_the_inheritance_visit() {
    let mut cfg = AppConfig::default();
    cfg.skill_prefs.skill_priorities.insert(200012, 2);
    let (lobby, shop) = (screen(SceneId::CultivationLobby), screen(SceneId::SkillPurchase));
    let opts = options();
    let mut g = game(ScenarioKind::Uaf, 31);
    g.skill_pt = 300;
    let mut visits = PreRaceSkillVisits::default();
    let mut ctx = ScenarioContext::new(&g, &lobby, &cfg, 0);
    ctx.flow_input.turn_options = &opts;
    ctx.skill_list.open = Some((6, 7));
    ctx.rule_turn.mandatory_race = Some(true);
    tapped(ctx.skill_visit_intent(&mut visits), (6, 7));
    ctx.screen = &shop;
    assert!(ctx.skill_visit_intent(&mut visits).is_none());
    // Back in the lobby the race is no longer announced.
    let mut back = ScenarioContext::new(&g, &lobby, &cfg, 0);
    back.flow_input.turn_options = &opts;
    back.skill_list.open = Some((6, 7));
    back.last_skill_visit = Some(31);
    assert!(back.skill_visit_intent(&mut visits).is_none());
    tapped(priority(&back), (9, 15));
}

#[test]
fn chosen_turns_count_only_when_they_are_the_chosen_timing() {
    let mut cfg = AppConfig::default();
    cfg.skill_prefs.mid_run_buy_turns = vec![40];
    cfg.skill_prefs.skill_priorities.insert(200012, 2);
    let lobby = screen(SceneId::CultivationLobby);
    let mut g = game(ScenarioKind::Uaf, 40);
    g.skill_pt = 300;
    let opened = |cfg: &AppConfig, last| {
        let mut ctx = ScenarioContext::new(&g, &lobby, cfg, 0);
        ctx.skill_list.open = Some((6, 7));
        ctx.last_skill_visit = last;
        (ctx.skill_visit_intent(&mut PreRaceSkillVisits::default()).is_some(), ctx.skill_visit_has_no_wishes())
    };
    assert_eq!(opened(&cfg, Some(31)), (false, false));
    cfg.skill_prefs.buy_timing = SkillBuyTiming::ChosenTurns;
    assert_eq!(opened(&cfg, Some(31)), (true, false));
    assert_eq!(opened(&cfg, Some(40)), (false, false), "a restart on the same turn");
    cfg.skill_prefs.skill_priorities.clear();
    assert_eq!(opened(&cfg, Some(31)), (false, true), "nothing named");
}

#[test]
fn a_visit_dated_on_a_goal_race_never_holds_up_the_race() {
    let (lobby, opts) = (screen(SceneId::CultivationLobby), options());
    let mut chosen = AppConfig::default();
    chosen.skill_prefs.skill_priorities.insert(200012, 2);
    chosen.skill_prefs.buy_timing = SkillBuyTiming::ChosenTurns;
    chosen.skill_prefs.mid_run_buy_turns = vec![55, 31];
    let mut g = game(ScenarioKind::Uaf, 31);
    g.skill_pt = 300;
    // The lobby of a goal race: its shop button was not read.
    let mut ctx = ScenarioContext::new(&g, &lobby, &chosen, 0);
    ctx.flow_input.turn_options = &opts;
    ctx.rule_turn.mandatory_race = Some(true);
    assert!(ctx.skill_visit_intent(&mut PreRaceSkillVisits::default()).is_none());
    tapped(priority(&ctx), (9, 15));
    g.turn = 32;
    let mut ctx = ScenarioContext::new(&g, &lobby, &chosen, 0);
    ctx.skill_list.open = Some((6, 7));
    tapped(ctx.skill_visit_intent(&mut PreRaceSkillVisits::default()), (6, 7));
}

#[test]
fn dated_priority_yields_to_mandatory_and_to_training_after_a_confirmed_skip() {
    let mut catalog = GameCatalog::default();
    catalog.set_races_for_test(vec![uma_brain::CatalogRaceCourse {
        id: 1011, grade: "G1".into(), turns: vec![34, 58],
        ..Default::default()
    }]);
    let mut cfg = AppConfig::default();
    cfg.races.target_races_by_turn.insert(58, 1011);
    cfg.races.enable_optional_g1 = true;
    cfg.races.enable_fan_farming = true;
    cfg.races.target_fans = 30_000;
    cfg.races.goal_check_lead_turns = 6;
    let lobby = screen(SceneId::CultivationLobby);
    let opts = options();
    for (day, due) in [(34, false), (58, true)] {
        let g = game(ScenarioKind::Uaf, day + 1);
        let mut ctx = ScenarioContext::new(&g, &lobby, &cfg, 0);
        ctx.flow_input.turn_options = &opts;
        ctx.bind_turn_priorities(&ObservedControls::default(), Some(&catalog), Some(100));
        assert_eq!(ctx.optional_race(), due);
        if due {
            tapped(priority(&ctx), (9, 15));
            ctx.skipped_optional_race_turn = true;
        }
        assert!(priority(&ctx).is_none());
        ctx.rule_turn.mandatory_race = Some(true);
        tapped(priority(&ctx), (9, 15));
    }
}

#[test]
fn missing_fans_race_on_a_free_day_only_when_no_planned_date_can_help() {
    let mut cfg = AppConfig::default();
    cfg.races.target_races_by_turn.insert(58, 1011);
    cfg.races.goal_check_lead_turns = 3;
    let lobby = screen(SceneId::CultivationLobby);
    let opts = options();
    let g = game(ScenarioKind::Uaf, 58);
    let mut ctx = ScenarioContext::new(&g, &lobby, &cfg, 0);
    ctx.flow_input.turn_options = &opts;
    ctx.planned_race_turns = vec![58];
    ctx.goal_fan_urgency = Some((2, 1200));
    assert!(priority(&ctx).is_none());
    ctx.goal_fan_urgency = Some((1, 1200));
    tapped(priority(&ctx), (9, 15));
    ctx.skipped_optional_race_turn = true;
    assert!(priority(&ctx).is_none(), "nothing suitable today, so the turn is trained");
    ctx.skipped_optional_race_turn = false;
    ctx.goal_fan_urgency = None;
    assert!(priority(&ctx).is_none());
    // The goal adds its race to a dated plan and never stops the career.
    ctx.goal_race = Some(uma_brain::race_planner::GoalRace::Places);
    tapped(priority(&ctx), (9, 15));
    ctx.skipped_optional_race_turn = true;
    assert!(priority(&ctx).is_none());
    ctx.rule_turn.mandatory_race = Some(true);
    tapped(priority(&ctx), (9, 15));
}
