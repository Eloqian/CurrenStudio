use super::*;
use crate::runtime_tests::{proposal, screen};
use crate::{ObservedControls, StateCommitter, Watchdog};
use uma_core::{AppConfig, SceneId, StateSource};
use uma_vision::{ObservedSkillEvolution, skill_scan::ScrollbarState};

fn setup() -> (crate::CommittedSnapshot, ScenarioRouter) {
    let mut committer = StateCommitter::new("test", StateSource::Vision);
    let game = committer.commit(proposal("evo")).unwrap();
    let router =
        ScenarioRouter::new(Default::default(), Watchdog::new(5_000, 20_000, 60_000, 0));
    (game, router)
}

#[test]
fn requires_dispatched_choice_and_unchanged_owner_and_policy() {
    let (game, mut router) = setup();
    let scr = screen(SceneId::SkillEvolution);
    let cfg = AppConfig::default();
    let mut list = ScenarioContext::new(&game, &scr, &cfg, 0);
    list.skill_list.evolution.insert(42);
    list.skill_list.evolution_select_tap = Some((1, 2));
    let mut modal = ScenarioContext::new(&game, &scr, &cfg, 1);
    modal.skill_list.evolution_confirm = Some(([42].into(), (3, 4)));
    let choice = router.propose(&list);
    assert!(matches!(choice.intent, ActionIntent::Tap { .. }));
    assert!(matches!(
        router.propose(&modal).intent,
        ActionIntent::Wait { .. }
    ));
    router.revert_unsent(&choice.identity, &choice.intent);
    router.note_evolution_dispatched(&choice.identity, &choice.intent);
    assert!(matches!(
        router.propose(&modal).intent,
        ActionIntent::Wait { .. }
    ));

    let choice = router.propose(&list);
    router.note_evolution_dispatched(&choice.identity, &choice.intent);
    assert!(matches!(
        router.propose(&list).intent,
        ActionIntent::Wait { .. }
    ));
    // The picker still shows the old choice: the touch was lost.
    list.now_ms = ANSWER_MS;
    let choice = router.propose(&list);
    assert!(matches!(choice.intent, ActionIntent::Tap { x: 1, y: 2, .. }));
    router.note_evolution_dispatched(&choice.identity, &choice.intent);
    assert!(matches!(
        router.propose(&modal).intent,
        ActionIntent::ConsumableTap { .. }
    ));
    let mut changed = cfg.clone();
    changed.skill_prefs.skill_priorities.insert(42, 10);
    let mut next = game.clone();
    next.identity.source_epoch.0 += 1;
    let mut other_run = game.clone();
    other_run.identity.run_id = "other".into();
    for (owner, policy, skill) in [
        (&game, &cfg, 43),
        (&game, &changed, 42),
        (&next, &cfg, 42),
        (&other_run, &cfg, 42),
    ] {
        let mut other = ScenarioContext::new(owner, &scr, policy, 2);
        other.skill_list.evolution_confirm = Some(([skill].into(), (3, 4)));
        assert!(matches!(
            router.propose(&other).intent,
            ActionIntent::Wait { .. }
        ));
    }
    router.clear_uncommitted();
    assert!(matches!(
        router.propose(&modal).intent,
        ActionIntent::Wait { .. }
    ));
}

#[test]
fn scrolls_to_verified_end_and_never_uses_affirmative_to_skip() {
    let (game, mut router) = setup();
    let scr = screen(SceneId::SkillEvolution);
    let mut cfg = AppConfig::default();
    let catalog = uma_brain::GameCatalog::from_parts(
        vec![],
        vec![]);
    let mut ctx = ScenarioContext::new(&game, &scr, &cfg, 0);
    let mut page = ObservedSkillEvolution {
        disabled_labels: vec!["disabled".into()],
        confirm_tap: Some((1, 2)),
        skip_tap: Some((3, 4)),
        list_rect_px: Some(uma_core::StageRect {
            x: 10,
            y: 10,
            width: 20,
            height: 80,
        }),
        ..Default::default()
    };
    let mut step = |page: &ObservedSkillEvolution| {
        let controls = ObservedControls {
            skill_evolution: Some(page.clone()),
            ..Default::default()
        };
        crate::vision_skill_shop::bind_skill_evolution(&mut ctx, &controls, Some(&catalog));
        router.decide(&ctx).intent
    };
    assert!(matches!(step(&page), ActionIntent::Wait { .. }));
    page.scrollbar = ScrollbarState::Bar {
        at_top: true,
        at_bottom: false,
    };
    assert!(matches!(step(&page), ActionIntent::Swipe { .. }));
    page.scrollbar = ScrollbarState::Bar {
        at_top: false,
        at_bottom: true,
    };
    page.has_unreadable_row = true;
    assert!(matches!(step(&page), ActionIntent::Wait { .. }));
    page.has_unreadable_row = false;
    page.skip_tap = None;
    assert!(matches!(step(&page), ActionIntent::Wait { .. }));
    page.skip_tap = Some((3, 4));
    assert!(matches!(step(&page), ActionIntent::Tap { x: 3, y: 4, .. }));

    cfg.skill_prefs.skip_skill_evolution = true;
    let mut skip = ScenarioContext::new(&game, &scr, &cfg, 0);
    skip.flow_input.continue_button = Some((1, 2));
    assert!(matches!(
        router.decide(&skip).intent,
        ActionIntent::Wait { .. }
    ));
}

#[test]
fn cold_resume_or_handoff_at_bottom_rewinds_to_top_before_confirming() {
    let (game, mut router) = setup();
    let scr = screen(SceneId::SkillEvolution);
    let mut cfg = AppConfig::default();
    cfg.skill_prefs.must_buy_skill_ids.push(201901);
    let skill = |id, name, group_id| uma_brain::CatalogSkill {
        id,
        name: String::from(name),
        group_id,
        rarity: 3,
        rate: 1,
        grade: 300,
        cost: 0,
        display_order: id as i32,
        category: 0,
    };
    let catalog = uma_brain::GameCatalog::from_parts(
        vec![],
        vec![skill(201901, "王牌较量", 20190), skill(201902, "正面较量", 20190)]);
    let mk_page = |label: &str, checked: bool, at_top: bool, at_bottom: bool| {
        ObservedSkillEvolution {
            options: vec![uma_vision::ObservedEvolutionOption {
                label: label.into(),
                checked,
                target: (10, if at_top { 20 } else { 60 }),
            }],
            confirm_tap: Some((50, 100)),
            skip_tap: Some((20, 50)),
            list_rect_px: Some(uma_core::StageRect {
                x: 10,
                y: 10,
                width: 20,
                height: 80,
            }),
            scrollbar: ScrollbarState::Bar { at_top, at_bottom },
            ..Default::default()
        }
    };
    let mut ctx = ScenarioContext::new(&game, &scr, &cfg, 0);
    let mut step = |page: ObservedSkillEvolution| {
        let controls = ObservedControls {
            skill_evolution: Some(page),
            ..Default::default()
        };
        crate::vision_skill_shop::bind_skill_evolution(&mut ctx, &controls, Some(&catalog));
        router.decide(&ctx).intent
    };
    // Simulate cold resume or post-handoff landing on bottom with lower-priority B checked.
    // An Unknown scrollbar frame or an empty top page (0 detected rows) must never open coverage.
    let mut unknown = mk_page("正面较量", true, false, true);
    unknown.scrollbar = ScrollbarState::Unknown;
    assert!(matches!(step(unknown), ActionIntent::Wait { .. }));
    let mut empty_top = mk_page("王牌较量", false, true, false);
    empty_top.options.clear();
    assert!(matches!(step(empty_top), ActionIntent::Wait { .. }));
    // Landing at bottom after an empty top page must still rewind UP, never confirm B alone.
    assert!(matches!(
        step(mk_page("正面较量", true, false, true)),
        ActionIntent::Swipe { y1, y2, .. } if y1 < y2
    ));
    // Reaching top sees higher-priority unchecked A and sweeps DOWN to finish coverage.
    assert!(matches!(
        step(mk_page("王牌较量", false, true, false)),
        ActionIntent::Swipe { y1, y2, .. } if y1 > y2
    ));
    // Bottom now completes coverage: rewinds UP to select A, which clears B, and confirms A.
    assert!(matches!(
        step(mk_page("正面较量", true, false, true)),
        ActionIntent::Swipe { y1, y2, .. } if y1 < y2
    ));
    assert!(matches!(
        step(mk_page("王牌较量", false, true, false)),
        ActionIntent::Tap { x: 10, y: 20, .. }
    ));
    assert!(matches!(
        step(mk_page("王牌较量", true, true, false)),
        ActionIntent::Swipe { y1, y2, .. } if y1 > y2
    ));
    assert!(matches!(
        step(mk_page("正面较量", false, false, true)),
        ActionIntent::Tap { x: 50, y: 100, .. }
    ));
}

/// 28 December: a trainee without an evolution of its own. The page of the scenario came first,
/// "返回" led to the end of the career, and that opened the same page again.
#[test]
fn the_scenario_page_is_left_forwards_when_nothing_came_before_it() {
    let (game, mut router) = setup();
    let cfg = AppConfig::default();
    let (go_on, back) = ((518, 1184), (201, 1183));
    let evolution = screen(SceneId::SkillEvolution);
    let end = screen(SceneId::SkillPurchase);
    let mut page = ScenarioContext::new(&game, &evolution, &cfg, 0);
    page.skill_list.evolution_go_on = Some(go_on);
    page.skill_list.evolution_back = Some(back);
    let went_on = tap(go_on, "go on without a scenario evolution");
    let went_back = tap(back, "go back to the evolution choice");

    // Started on this page, the program cannot know. It goes back once and then forwards.
    assert_eq!(router.decide(&page).intent, went_back);
    router.decide(&ScenarioContext::new(&game, &end, &cfg, 3_000));
    // A picture on which nothing is read yet tells nothing.
    router.decide(&ScenarioContext::new(&game, &evolution, &cfg, 5_000));
    page.now_ms = 6_000;
    assert_eq!(router.decide(&page).intent, went_on);
    // So does the question behind it.
    page.now_ms = 9_000;
    page.skill_list.evolution_go_on = Some((519, 835));
    assert_eq!(router.decide(&page).intent, tap((519, 835), "go on without a scenario evolution"));

    // With a choice in front of it, that choice has to be the program's own.
    router.decide(&ScenarioContext::new(&game, &end, &cfg, 20_000));
    let mut choice = ScenarioContext::new(&game, &evolution, &cfg, 21_000);
    choice.skill_list.evolution_rows.push((42, 4, (0, None), (64, 400)));
    router.decide(&choice);
    router.clear_uncommitted();
    page.now_ms = 24_000;
    page.skill_list.evolution_go_on = Some(go_on);
    assert_eq!(router.decide(&page).intent, went_back);
}
