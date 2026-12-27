use super::{bind_skill_evolution, resolve_evolved_skill_ids};
use crate::vision_skill_shop::{
    navigation::tap_act,
    opt_tests::{opt_catalog, vision_game},
};
use crate::{ConsumableLedger, ObservedControls, ScenarioContext, ScenarioRouter, Watchdog};
use uma_core::{ActionIntent, AppConfig, ConsumableKind, SceneId};
use uma_vision::{ObservedEvolutionOption, ObservedSkillEvolution, skill_scan::ScrollbarState};

fn router() -> ScenarioRouter {
    ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0))
}

fn row(label: &str, y: i32, checked: bool) -> ObservedEvolutionOption {
    ObservedEvolutionOption {
        label: label.into(),
        checked,
        target: (10, y),
    }
}

fn page(options: Vec<ObservedEvolutionOption>) -> ObservedSkillEvolution {
    ObservedSkillEvolution {
        options,
        scrollbar: ScrollbarState::NoBar,
        confirm_tap: Some((50, 100)),
        ..Default::default()
    }
}

fn modal(labels: &[&str], complete: bool) -> ObservedSkillEvolution {
    ObservedSkillEvolution {
        is_confirm_modal: !complete,
        is_complete_modal: complete,
        modal_skill_labels: labels.iter().map(|s| s.to_string()).collect(),
        confirm_tap: Some((60, 90)),
        ..Default::default()
    }
}

fn bind(ctx: &mut ScenarioContext<'_>, evo: ObservedSkillEvolution) {
    let controls = ObservedControls {
        skill_evolution: Some(evo),
        ..Default::default()
    };
    ctx.flow_input.continue_button = Some((20, 40));
    bind_skill_evolution(ctx, &controls, Some(&opt_catalog()));
}

#[test]
fn offscreen_and_unreadable_options_do_not_authorize_continue_or_skip() {
    let (g, scr) = (
        vision_game(500),
        crate::runtime_tests::screen(SceneId::SkillEvolution),
    );
    for skip in [false, true] {
        let mut cfg = AppConfig::default();
        cfg.skill_prefs.skip_skill_evolution = skip;
        let mut ctx = ScenarioContext::new(&g, &scr, &cfg, 0);
        let mut evo = ObservedSkillEvolution {
            disabled_labels: vec!["短途齿轮".into()],
            confirm_tap: Some((20, 40)),
            scrollbar: ScrollbarState::Bar {
                at_top: true,
                at_bottom: false,
            },
            list_rect_px: Some(uma_core::StageRect {
                x: 10,
                y: 30,
                width: 60,
                height: 100,
            }),
            ..Default::default()
        };
        bind(&mut ctx, evo.clone());
        assert!(ctx.skill_list.scroll.is_some());
        assert!(
            ctx.skill_list.evolution_skip.is_none() && ctx.flow_input.continue_button.is_none()
        );
        evo.scrollbar = ScrollbarState::NoBar;
        evo.has_unreadable_row = true;
        bind(&mut ctx, evo.clone());
        assert!(ctx.flow_input.continue_button.is_none());
        evo.has_unreadable_row = false;
        bind(&mut ctx, evo);
        assert!(ctx.flow_input.continue_button.is_none());
    }
}

#[test]
fn two_checked_evolutions_keep_the_portfolio_until_exact_completion_reconciles() {
    let game = vision_game(500);
    let screen = crate::runtime_tests::screen(SceneId::SkillEvolution);
    let cfg = AppConfig::default();
    let mut ctx = ScenarioContext::new(&game, &screen, &cfg, 0);
    let mut router = router();
    let both = page(vec![row("正面较量", 20, true), row("短途齿轮", 60, true)]);
    bind(&mut ctx, both);
    assert_eq!(ctx.skill_list.evolution, [200652, 201902].into());
    assert_eq!(
        router.decide(&ctx).intent,
        tap_act((50, 100), "confirm checked evolution")
    );

    let invalid = [
        vec![],
        vec!["正面较量"],
        vec!["正面较量", "王牌较量"],
        vec!["正面较量", "短途齿轮", "顺时针○"],
        vec!["正面较量", "短途齿轮", "正面较量"],
        vec!["正面较量", ""],
        vec!["正面较量", "未知"],
        vec!["正画较量", "短途齿轮"],
    ];
    for labels in &invalid {
        let mut overlay = modal(labels, false);
        overlay.options = vec![row("正面较量", 20, true)];
        bind(&mut ctx, overlay);
        assert!(ctx.skill_list.evolution.is_empty() && ctx.flow_input.continue_button.is_none());
        assert!(matches!(
            router.decide(&ctx).intent,
            ActionIntent::Wait { .. }
        ));
    }
    bind(&mut ctx, modal(&["短途齿轮", "正面较量"], false));
    let ActionIntent::ConsumableTap {
        action_key,
        consumable,
        ..
    } = router.decide(&ctx).intent
    else {
        panic!("expected one purchase");
    };
    assert_eq!(consumable, ConsumableKind::PurchaseSkill);
    assert_eq!(action_key, "evolve-200652,201902");
    let mut ledger = ConsumableLedger::new();
    let tx = ledger
        .begin_intended(consumable, action_key, game.identity.commit_seq)
        .unwrap()
        .tx_id;
    ledger.mark_dispatched(tx).unwrap();

    let valid = vec!["正面较量", "短途齿轮"];
    for labels in invalid.iter().chain([&valid]) {
        let complete = modal(labels, true);
        let controls = ObservedControls {
            evolved_skill_ids: resolve_evolved_skill_ids(
                &complete.modal_skill_labels,
                &opt_catalog(),
            ),
            skill_evolution: Some(complete.clone()),
            ..Default::default()
        };
        let mut flow = controls.as_flow_input();
        // Old purchase evidence cannot replace a partially readable completion modal.
        flow.skills = Some(crate::flow::SkillScreen {
            purchased: &[(201902, 0), (200652, 0)],
            purchase_path: &[],
            offers: &[],
            finish: (1, 2),
        });
        if let Some(note) = crate::runtime_parity::state::matching_receipt(
            ledger.active().unwrap(),
            None,
            &flow,
            &controls,
            &game,
            &screen,
        ) {
            ledger.mark_reconciled(tx, note).unwrap();
        }
        ctx.awaiting_receipt = ledger.active().is_some();
        bind(&mut ctx, complete);
        assert!(ctx.flow_input.continue_button.is_none());
        if labels != &valid {
            assert!(ctx.awaiting_receipt && ctx.skill_list.evolution_complete.is_none());
            assert!(matches!(
                router.decide(&ctx).intent,
                ActionIntent::Wait { .. }
            ));
        } else {
            assert_eq!(
                router.decide(&ctx).intent,
                tap_act((60, 90), "finish evolutions")
            );
        }
    }
    assert_eq!(
        ledger.history()[0].receipt_note.as_deref(),
        Some("evolve-settled-200652,201902")
    );
}

#[test]
fn missing_checks_are_added_without_deselecting_other_families() {
    let game = vision_game(500);
    let screen = crate::runtime_tests::screen(SceneId::SkillEvolution);
    let cfg = AppConfig::default();
    let mut ctx = ScenarioContext::new(&game, &screen, &cfg, 0);
    let mut router = router();
    let mut rows = vec![
        row("正面较量", 20, true),
        row("顺时针○", 40, false),
        row("短途齿轮", 60, false),
    ];
    let labels = ["正面较量", "顺时针○", "短途齿轮"];
    for i in [1, 2] {
        bind(&mut ctx, page(rows.clone()));
        assert_eq!(
            router.decide(&ctx).intent,
            tap_act(rows[i].target, "select planned evolution")
        );
        assert!(matches!(
            router.decide(&ctx).intent,
            ActionIntent::Wait { .. }
        ));
        bind(&mut ctx, modal(&labels, false));
        assert!(matches!(
            router.decide(&ctx).intent,
            ActionIntent::Wait { .. }
        ));
        rows[i].checked = true;
    }
    bind(&mut ctx, page(rows));
    assert_eq!(
        router.decide(&ctx).intent,
        tap_act((50, 100), "confirm checked evolution")
    );
    bind(&mut ctx, modal(&labels, false));
    assert!(
        matches!(router.decide(&ctx).intent, ActionIntent::ConsumableTap { action_key, .. }
        if action_key == "evolve-200012,200652,201902")
    );
}

#[test]
fn uncheck_only_banned_or_competing_rows_and_wait_for_changed_checks() {
    let game = vision_game(500);
    let screen = crate::runtime_tests::screen(SceneId::SkillEvolution);
    let mut cfg = AppConfig::default();
    cfg.skill_prefs.banned_skill_ids.push(200652);
    cfg.skill_prefs.skill_priorities.insert(201902, 5);
    let mut ctx = ScenarioContext::new(&game, &screen, &cfg, 0);
    let mut router = router();
    let mut rows = vec![row("短途齿轮", 60, true), row("正面较量", 20, false)];
    let mut unreadable = page(rows.clone());
    unreadable.has_unreadable_row = true;
    bind(&mut ctx, unreadable);
    assert!(matches!(
        router.decide(&ctx).intent,
        ActionIntent::Wait { .. }
    ));
    bind(&mut ctx, page(rows.clone()));
    assert_eq!(ctx.skill_list.evolution, [201902].into());
    assert!(ctx.flow_input.continue_button.is_none());
    let uncheck = router.propose(&ctx);
    assert_eq!(
        uncheck.intent,
        tap_act((10, 60), "uncheck extra evolution option")
    );
    router.revert_unsent(&uncheck.identity, &uncheck.intent);
    assert_eq!(router.decide(&ctx).intent, uncheck.intent);
    assert!(matches!(
        router.decide(&ctx).intent,
        ActionIntent::Wait { .. }
    ));
    bind(&mut ctx, modal(&["正面较量"], false));
    assert!(matches!(
        router.decide(&ctx).intent,
        ActionIntent::Wait { .. }
    ));
    rows[0].checked = false;
    rows[1].checked = true;
    rows.push(row("王牌较量", 40, true));
    bind(&mut ctx, page(rows.clone()));
    assert_eq!(ctx.skill_list.evolution, [201901, 201902].into());
    assert_eq!(
        router.decide(&ctx).intent,
        tap_act((10, 40), "uncheck extra evolution option")
    );
    rows[2].checked = false;
    bind(&mut ctx, page(rows));
    assert_eq!(
        router.decide(&ctx).intent,
        tap_act((50, 100), "confirm checked evolution")
    );
    bind(&mut ctx, modal(&["正面较量", "短途齿轮"], false));
    assert!(ctx.skill_list.evolution_confirm.is_none());
    bind(&mut ctx, modal(&["正面较量"], false));
    assert!(
        matches!(router.decide(&ctx).intent, ActionIntent::ConsumableTap { action_key, .. }
        if action_key == "evolve-201902")
    );
}

fn scrolling_page(
    options: Vec<ObservedEvolutionOption>,
    at_bottom: bool,
) -> ObservedSkillEvolution {
    ObservedSkillEvolution {
        scrollbar: ScrollbarState::Bar {
            at_top: !at_bottom,
            at_bottom,
        },
        list_rect_px: Some(uma_core::StageRect {
            x: 0,
            y: 10,
            width: 80,
            height: 80,
        }),
        ..page(options)
    }
}

fn family_priority_across_pages(already_checked: bool, must_buy: bool) {
    let game = vision_game(500);
    let screen = crate::runtime_tests::screen(SceneId::SkillEvolution);
    let mut cfg = AppConfig::default();
    if must_buy {
        cfg.skill_prefs.must_buy_skill_ids.push(201901);
    } else {
        cfg.skill_prefs.skill_priorities.insert(201901, 10);
    }
    let mut ctx = ScenarioContext::new(&game, &screen, &cfg, 0);
    let mut router = router();
    let top = |checked| scrolling_page(vec![row("正面较量", 20, checked)], false);
    let bottom = |checked| scrolling_page(vec![row("王牌较量", 60, checked)], true);

    bind(&mut ctx, top(already_checked));
    assert!(matches!(router.decide(&ctx).intent, ActionIntent::Swipe { y1, y2, .. } if y1 > y2));
    bind(&mut ctx, bottom(false));
    assert_eq!(
        router.decide(&ctx).intent,
        tap_act((10, 60), "select planned evolution")
    );
    bind(&mut ctx, modal(&["王牌较量"], false));
    assert!(matches!(
        router.decide(&ctx).intent,
        ActionIntent::Wait { .. }
    ));
    bind(&mut ctx, bottom(true));
    if already_checked {
        assert!(
            matches!(router.decide(&ctx).intent, ActionIntent::Swipe { y1, y2, .. } if y1 < y2)
        );
        bind(&mut ctx, top(true));
        assert_eq!(
            router.decide(&ctx).intent,
            tap_act((10, 20), "uncheck extra evolution option")
        );
        bind(&mut ctx, top(false));
    }
    assert_eq!(
        router.decide(&ctx).intent,
        tap_act((50, 100), "confirm checked evolution")
    );
    bind(&mut ctx, modal(&["王牌较量"], false));
    assert!(
        matches!(router.decide(&ctx).intent, ActionIntent::ConsumableTap { action_key, .. }
        if action_key == "evolve-201901")
    );
}

#[test]
fn scans_before_selecting_the_higher_priority_family_member_on_page_two() {
    family_priority_across_pages(false, false);
    family_priority_across_pages(false, true);
}

#[test]
fn returns_to_uncheck_a_lower_priority_family_member_before_confirming() {
    family_priority_across_pages(true, false);
    family_priority_across_pages(true, true);
}

#[test]
fn scans_then_checks_independent_families_and_confirms_the_full_evolution_portfolio() {
    let game = vision_game(500);
    let screen = crate::runtime_tests::screen(SceneId::SkillEvolution);
    let cfg = AppConfig::default();
    let mut ctx = ScenarioContext::new(&game, &screen, &cfg, 0);
    let mut router = router();
    let top = |checked| scrolling_page(vec![row("正面较量", 20, checked)], false);
    let mut middle = scrolling_page(vec![], false);
    middle.scrollbar = ScrollbarState::Bar {
        at_top: false,
        at_bottom: false,
    };
    middle.disabled_labels.push("顺时针○".into());

    bind(&mut ctx, top(false));
    assert!(matches!(router.decide(&ctx).intent, ActionIntent::Swipe { y1, y2, .. } if y1 > y2));
    bind(&mut ctx, middle.clone());
    assert!(matches!(router.decide(&ctx).intent, ActionIntent::Swipe { y1, y2, .. } if y1 > y2));
    // Equal priority within the first family resolves consistently across pages.
    let bottom = |checked| {
        scrolling_page(
            vec![row("王牌较量", 20, false), row("短途齿轮", 60, checked)],
            true,
        )
    };
    bind(&mut ctx, bottom(false));
    assert_eq!(
        router.decide(&ctx).intent,
        tap_act((10, 60), "select planned evolution")
    );
    bind(&mut ctx, bottom(true));
    assert!(matches!(router.decide(&ctx).intent, ActionIntent::Swipe { y1, y2, .. } if y1 < y2));
    bind(&mut ctx, middle);
    assert!(matches!(router.decide(&ctx).intent, ActionIntent::Swipe { y1, y2, .. } if y1 < y2));
    bind(&mut ctx, top(false));
    assert_eq!(
        router.decide(&ctx).intent,
        tap_act((10, 20), "select planned evolution")
    );
    bind(&mut ctx, top(true));
    assert_eq!(
        router.decide(&ctx).intent,
        tap_act((50, 100), "confirm checked evolution")
    );
    bind(&mut ctx, modal(&["短途齿轮"], false));
    assert!(matches!(
        router.decide(&ctx).intent,
        ActionIntent::Wait { .. }
    ));
    bind(&mut ctx, modal(&["正面较量", "短途齿轮"], false));
    assert!(
        matches!(router.decide(&ctx).intent, ActionIntent::ConsumableTap { action_key, .. }
        if action_key == "evolve-200652,201902")
    );
}

#[test]
fn offscreen_checks_belong_only_to_the_current_evolution_visit() {
    let game = vision_game(500);
    let screen = crate::runtime_tests::screen(SceneId::SkillEvolution);
    let other = crate::runtime_tests::screen(SceneId::RaceResult);
    let cfg = AppConfig::default();
    for change in ["policy", "run", "epoch", "exit", "clear"] {
        let mut router = router();
        let mut ctx = ScenarioContext::new(&game, &screen, &cfg, 0);
        bind(
            &mut ctx,
            scrolling_page(vec![row("正面较量", 20, true)], false),
        );
        assert!(matches!(
            router.decide(&ctx).intent,
            ActionIntent::Swipe { .. }
        ));
        let mut next = game.clone();
        let mut policy = cfg.clone();
        match change {
            "policy" => {
                policy.skill_prefs.banned_skill_ids.push(200652);
            }
            "run" => next.identity.run_id.push_str("-next"),
            "epoch" => next.identity.source_epoch.0 += 1,
            "exit" => {
                router.decide(&ScenarioContext::new(&game, &other, &cfg, 1));
            }
            "clear" => router.clear_uncommitted(),
            _ => unreachable!(),
        }
        let mut ctx = ScenarioContext::new(&next, &screen, &policy, 2);
        let mut bottom = scrolling_page(vec![], true);
        bottom.disabled_labels.push("短途齿轮".into());
        bottom.skip_tap = Some((20, 50));
        // Invalidated portfolio at bottom must rewind to top before confirming or skipping.
        bind(&mut ctx, bottom.clone());
        assert!(
            matches!(router.decide(&ctx).intent, ActionIntent::Swipe { y1, y2, .. } if y1 < y2),
            "{change}"
        );
        let mut empty_top = scrolling_page(vec![], false);
        empty_top.disabled_labels.push("顺时针○".into());
        bind(&mut ctx, empty_top);
        assert!(
            matches!(router.decide(&ctx).intent, ActionIntent::Swipe { y1, y2, .. } if y1 > y2),
            "{change}"
        );
        bind(&mut ctx, bottom);
        assert_eq!(
            router.decide(&ctx).intent,
            tap_act((20, 50), "skip skill evolution"),
            "{change}"
        );
    }
}
