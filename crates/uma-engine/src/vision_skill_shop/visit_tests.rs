use super::*;
use uma_core::InputLease;

#[test]
fn turn_67_pre_race_completion_cannot_release_the_final_hub() {
    let mut v = Visit::new();
    v.game.turn = 67;
    v.game.skill_pt = 200;
    v.config.skill_prefs.min_pt_to_buy = 150;
    let id = &v.game.identity;
    let sig = skill_policy_signature(&v.config);
    v.router.mark_skills_finished_for(id, 67, false, sig);
    assert!(v.router.is_skills_finished_for(id, 67, false, sig));
    assert!(!v.router.is_skills_finished_for(id, 67, true, sig));
    let screen = crate::runtime_tests::screen(SHOP);
    let mut ctx = ScenarioContext::new(&v.game, &screen, &v.config, 1);
    ctx.skill_list.open = Some((1, 1));
    ctx.flow_input.continue_button = Some((2, 2));
    assert_eq!(v.router.decide(&ctx).intent, tap_act((1, 1), "open post-run skill purchase"));
    v.router.mark_skills_finished_for(id, 67, true, sig);
    assert_eq!(v.router.decide(&ctx).intent, tap_act((2, 2), "finish post-run skill hub"));
    assert!(!v.router.is_skills_finished_for(id, 66, true, sig));
    assert!(!v.router.is_skills_finished_for(id, 67, false, sig));
    v.config.skill_prefs.skip_unknown_skills = true;
    assert!(!v.router.is_skills_finished_for(id, 67, true, skill_policy_signature(&v.config)));
}

#[test]
fn lease_handoffs_require_new_evidence_before_max_turn() {
    let svc = crate::EngineService::new(AppConfig::default());
    let mut g = vision_game(220);
    g.turn = 60;
    for scene in [SHOP, SceneId::CultivationLobby, SceneId::Training, SceneId::RaceEntry] {
        {
            let mut rt = svc.runtime.lock().unwrap();
            let post = scene == SHOP;
            rt.post_career_run_id = post.then(|| g.identity.run_id.clone());
            rt.vision_skill_shop.observe_visit_phase(&g, scene, post, false);
            assert_ne!(rt.vision_skill_shop.visit_phase(), SkillVisitPhase::Unknown);
        }
        svc.set_input_lease(InputLease::HudReadOnly);
        svc.set_input_lease(InputLease::Auto);
        let mut rt = svc.runtime.lock().unwrap();
        assert!(rt.post_career_run_id.is_none());
        rt.vision_skill_shop.observe_visit_phase(&g, SHOP, false, false);
        assert_eq!(rt.vision_skill_shop.visit_phase(), SkillVisitPhase::Unknown);
    }
    svc.runtime.lock().unwrap().post_career_run_id = Some(g.identity.run_id.clone());
    svc.try_set_run_status(crate::SessionRunStatus::Running).unwrap();
    assert!(svc.runtime.lock().unwrap().post_career_run_id.is_none());
}

const WHITE: &str = "正面较量";
const GOLD: &str = "王牌较量";

fn offers(sp: u32, rows: &[(&str, Option<u32>, SkillPlusState)], staged: bool) -> ObservedControls {
    let mut controls = page(staged);
    let shop = controls.skill_shop.as_mut().unwrap();
    shop.skill_pt = Some(sp);
    shop.cards = rows.iter().map(|&(name, price, state)| card(name, price, state)).collect();
    shop.status_tap = None;
    controls
}

fn checkout(v: &mut Visit, frame: u64, name: &str, sp: u32, cost: u32) {
    let staged = offers(sp - cost, &[(name, Some(cost), SkillPlusState::Disabled)], true);
    assert_eq!(v.step(frame, SHOP, staged, None), tap_act((40, 120), "confirm vision skill purchase"));
    let mut confirm = modal();
    confirm.skill_modal = Some(SkillModal::Checkout { before: sp, after: sp - cost, labels: vec![name.into()] });
    assert!(matches!(v.step(frame + 1, SHOP, confirm, None), ActionIntent::ConsumableTap { .. }));
}

fn upgrade_visit() -> Visit {
    let mut v = Visit::new();
    v.catalog = super::super::opt_tests::opt_catalog();
    v.game.skill_pt = 220;
    v.track = ShopContext::breeding_fixture();
    v.track.visit_phase = SkillVisitPhase::PostCareer;
    v.config.skill_prefs.min_pt_to_buy = 150;
    v.config.skill_prefs.must_buy_skill_ids = vec![201901];
    v
}

#[test]
fn hard_gold_upgrade_survives_220_to_120_debit_below_150_entry_minimum() {
    use SkillPlusState::*;
    for price in [Some(120), Some(121), None] {
        let mut v = upgrade_visit();
        let first = offers(220, &[(WHITE, Some(100), Available), (GOLD, Some(120), Disabled)], false);
        assert_eq!(v.step(1, SHOP, first, None), tap_act((80, 90), format!("stage skill: {WHITE}")));
        checkout(&mut v, 2, WHITE, 220, 100);
        let next = || {
            let mut rows = vec![(WHITE, None, Acquired)];
            if price.is_some() {
                rows.push((GOLD, price, Available));
            }
            offers(120, &rows, false)
        };
        assert!(matches!(v.step(4, SHOP, next(), None), ActionIntent::Wait { reason, .. } if reason.contains("rescan")));
        assert_eq!(v.shop.learned.as_deref(), Some(&[201902][..]));
        let action = v.step(5, SHOP, next(), None);
        if price != Some(120) {
            assert_eq!(action, tap_act((10, 145), "finish vision skill shop"), "the must-buy skill is out of reach");
            continue;
        }
        assert_eq!(action, tap_act((80, 90), format!("stage skill: {GOLD}")));
        checkout(&mut v, 6, GOLD, 120, 120);
        let final_page = offers(0, &[(GOLD, None, Acquired)], false);
        assert_eq!(v.step(8, SHOP, final_page, None), tap_act((10, 145), "finish vision skill shop"));
        assert_eq!(v.shop.learned.as_deref(), Some(&[201901][..]));
        assert_eq!(v.shop.spent_this_visit, 220);
    }
}

#[test]
fn legacy_dispatch_binds_the_mid_career_exit_and_rescans_at_the_final_hub() {
    let mut v = upgrade_visit();
    v.config.skill_prefs.must_buy_skill_ids.clear();
    v.game.turn = 67;
    v.track.visit_phase = SkillVisitPhase::Unknown;
    v.shop.observe_visit_phase(&v.game, SceneId::RaceEntry, false, false);
    let empty = || offers(0, &[(WHITE, None, SkillPlusState::Acquired)], false);
    assert_eq!(v.step(1, SHOP, empty(), None), tap_act((10, 145), "finish vision skill shop"));
    let sig = skill_policy_signature(&v.config);
    let post = v.shop.visit_phase() == SkillVisitPhase::PostCareer;
    v.router.mark_skills_finished_for(&v.game.identity, 67, post, sig);
    assert!(v.router.is_skills_finished_for(&v.game.identity, 67, false, sig));
    assert!(!v.router.is_skills_finished_for(&v.game.identity, 67, true, sig));
    v.track.visit_phase = SkillVisitPhase::PostCareer;
    v.config.skill_prefs.must_buy_skill_ids = vec![201901];
    assert_eq!(v.step(2, SHOP, empty(), None), tap_act((10, 145), "finish vision skill shop"));
    assert_eq!(v.shop.visit_seq, 2);
}

#[test]
fn reprojects_on_identity_change() {
    let mut v = Visit::new();
    v.record(AptitudeProvenance::VisualPrepConfirm);
    v.game.identity.source_epoch.0 += 1;
    v.tracker.invalidate_on_run_or_handoff(&v.game.identity, None, false);
    let open = tap_act((80, 15), "open trainee status for aptitudes");
    assert_eq!(v.step(1, SHOP, page(false), None), open);
    assert!(v.tracker.current().is_none());
    let visit = v.shop.visit_seq;
    v.shop.sync_scene(SceneId::Training, &v.game.identity, v.game.turn);
    v.shop.sync_scene(SceneId::Training, &v.game.identity, v.game.turn);
    assert_eq!(v.step(2, SHOP, page(false), None), open);
    assert_eq!(v.shop.visit_seq, visit + 1);

    let mut v = Visit::new();
    v.config.skill_prefs.must_buy_skill_ids.clear();
    v.config.skill_prefs.buy_rule = uma_core::SkillBuyRule::BestValue;
    v.track = ShopContext { visit_phase: SkillVisitPhase::PostCareer, ..ShopContext::breeding_fixture() };
    assert_eq!(v.step(1, SHOP, page(false), None), open);
    v.step(2, SceneId::SystemModal, Default::default(), Some(&STATUS));
    assert!(matches!(v.step(3, SHOP, page(false), None), ActionIntent::Tap { y: 90, .. }));
}



#[test]
fn shop_projection_does_not_rebind_a_hidden_trainee_or_repeat_scene_invalidation() {
    let mut v = Visit::new();
    v.tracker.record_visual(
        &v.game.identity, 30, Some(42), AptitudeProvenance::VisualStatusPanel, GRADES,
    );
    let revision = v.tracker.current().unwrap().revision;
    // The hub already owns identity and inheritance. A shop overlay has no
    // fresh identity or scene evidence and must only consume its projection.
    assert!(matches!(v.step(1, SHOP, page(false), None), ActionIntent::Tap { y: 90, .. }));
    let observed = v.tracker.current().unwrap();
    assert!(!observed.stale);
    assert_eq!(observed.revision, revision);
}



#[test]
fn pause_preserves_the_observed_final_hub_but_not_payment_authority() {
    let svc = crate::EngineService::new(AppConfig::default());
    svc.try_set_run_status(crate::SessionRunStatus::Running).unwrap();
    let mut g = vision_game(200);
    g.turn = 60;
    {
        let mut rt = svc.runtime.lock().unwrap();
        rt.vision_skill_shop.observe_visit_phase(&g, SHOP, true, false);
        rt.post_career_run_id = Some(g.identity.run_id.clone());
        rt.vision_skill_shop.staged.insert(200351, 100);
    }
    svc.set_run_status(crate::SessionRunStatus::paused("manual"));
    svc.try_set_run_status(crate::SessionRunStatus::Running).unwrap();
    let mut rt = svc.runtime.lock().unwrap();
    assert_eq!(rt.post_career_run_id.as_ref(), Some(&g.identity.run_id));
    assert!(rt.vision_skill_shop.staged.is_empty());
    assert_eq!(rt.vision_skill_shop.visit_phase(), SkillVisitPhase::PostCareer);
    g.identity.run_id.push_str("-new");
    rt.vision_skill_shop.observe_visit_phase(&g, SHOP, false, false);
    assert_eq!(rt.vision_skill_shop.visit_phase(), SkillVisitPhase::Unknown);
    g.turn = g.max_turn;
    rt.vision_skill_shop.observe_visit_phase(&g, SHOP, false, false);
    assert_eq!(rt.vision_skill_shop.visit_phase(), SkillVisitPhase::PostCareer);
}

#[test]
fn below_the_threshold_not_even_a_must_buy_skill_opens_the_shop() {
    let mut v = Visit::new();
    v.game.skill_pt = 0;
    v.config.skill_prefs.must_buy_skill_ids.clear();
    v.config.skill_prefs.must_buy_skill_ids = vec![200351];
    v.config.skill_prefs.min_pt_to_buy = 300;
    let s = crate::runtime_tests::screen(SHOP);
    let mut ctx = ScenarioContext::new(&v.game, &s, &v.config, 1);
    ctx.skill_list.open = Some((11, 11));
    ctx.flow_input.continue_button = Some((22, 22));
    assert_eq!(v.router.decide(&ctx).intent, tap_act((22, 22), "finish zero-pt skill screen"));
}

#[test]
fn post_career_requotes_leftover_sp_without_refilling_the_cap() {
    let mut v = upgrade_visit();
    v.config.skill_prefs.must_buy_skill_ids.clear();
    v.config.skill_prefs.max_discount_only = true;
    v.config.skill_prefs.staged_budgets = vec![uma_core::config_parity::StagedSkillBudget {
        min_turn: 60, max_turn: 65, max_spend_pt: Some(215), reserve_pt: 5,
        allow_fallback_skills: true, ..Default::default()
    }];
    let first = offers(220, &[(WHITE, Some(100), SkillPlusState::Available)], false);
    assert_eq!(v.step(1, SHOP, first, None), tap_act((80, 90), format!("stage skill: {WHITE}")));
    checkout(&mut v, 2, WHITE, 220, 100);
    let next = || offers(120, &[(WHITE, None, SkillPlusState::Acquired),
        (GOLD, Some(115), SkillPlusState::Available)], false);
    assert!(matches!(v.step(4, SHOP, next(), None), ActionIntent::Wait { .. }));
    assert_eq!(v.step(5, SHOP, next(), None), tap_act((80, 90), format!("stage skill: {GOLD}")));
    let prefs = v.shop.budget_for_round(&v.config.skill_prefs, Some(60));
    assert_eq!(prefs.staged_budgets[0].max_spend_pt, Some(115));
    assert_eq!(prefs.staged_budgets[0].reserve_pt, 5);
}

#[test]
fn a_dialog_mistaken_for_an_event_keeps_the_cart() {
    let g = vision_game(500);
    for (scene, kept) in [(SceneId::EventChoice, true), (SceneId::CultivationLobby, false)] {
        let mut ctrl = VisionSkillShopController::default();
        ctrl.sync_scene(SHOP, &g.identity, g.turn);
        ctrl.staged.insert(201901, 180);
        ctrl.sync_scene(scene, &g.identity, g.turn);
        assert_eq!(!ctrl.staged.is_empty(), kept, "{scene:?}");
    }
}

#[test]
fn a_restarted_shop_discards_the_scan_without_refilling_this_turn() {
    for other_run in [false, true] {
        let mut v = upgrade_visit();
        v.shop.observe_visit_phase(&v.game, SHOP, true, false);
        v.shop.spent_this_visit = 100;
        v.shop.rescan_rounds = 2;
        v.shop.staged.insert(201901, 120);
        v.shop.phase = ShopPhase::Exit(ShopExitOutcome::InsufficientEvidence);
        v.shop.restart_scan();
        assert!(v.shop.staged.is_empty());
        assert!(matches!(v.shop.phase, ShopPhase::RewindingToTop { swipes: 0 }));
        for scene in [SceneId::TitleStart, SceneId::Home, SceneId::RaceResult, SHOP] {
            v.shop.observe_visit_phase(&v.game, scene, scene == SHOP, false);
        }
        assert_eq!((v.shop.spent_this_visit, v.shop.rescan_rounds), (100, 2));
        if other_run {
            v.game.identity.run_id.push_str("-new");
        } else {
            v.game.turn += 1;
        }
        v.shop.observe_visit_phase(&v.game, SHOP, true, false);
        assert_eq!((v.shop.spent_this_visit, v.shop.rescan_rounds), (0, 0));
    }
}
