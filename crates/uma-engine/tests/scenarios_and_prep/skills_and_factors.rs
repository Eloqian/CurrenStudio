use super::*;

#[test]
fn skills_scroll_purchase_evolve_and_return_to_training() {
    let (g, lobby, mut cfg) = (
        CommittedSnapshot {
            turn: 13,
            ..game(Uaf)
        },
        screen(CultivationLobby),
        AppConfig::default(),
    );
    cfg.skill_prefs.buy_rule = uma_core::SkillBuyRule::BestValue;
    cfg.skill_prefs.avoid_double_circle = true;
    let (mut ctx, mut router) = (ScenarioContext::new(&g, &lobby, &cfg, 0), router());
    let skills = screen(SkillPurchase);
    ctx.screen = &skills;
    ctx.flow_input.skills = Some(flow::SkillScreen {
        purchase_path: &[(9, 10)],
        purchased: &[],
        offers: &[],
        finish: (1, 2),
    });
    ctx.skill_list.scroll = Some(swipe());
    assert!(matches!(
        router.decide(&ctx).intent,
        ActionIntent::Swipe { .. }
    ));
    ctx.skill_list.details.push((9, (3, 4)));
    tapped(router.decide(&ctx).intent, (3, 4));
    ctx.flow_input.skills.as_mut().unwrap().offers = &[(9, 10, (3, 5))];
    assert!(matches!(
        router.decide(&ctx).intent,
        ActionIntent::Wait { .. }
    ));
    ctx.skill_list.traits.push(SkillTraits {
        id: 9,
        double_circle: false,
        max_discount: false,
    });
    spent(
        router.decide(&ctx).intent,
        PurchaseSkill,
        "skill-9-10",
        (3, 5),
    );
    ctx.flow_input.skills.as_mut().unwrap().purchased = &[(9, 10)];
    tapped(router.decide(&ctx).intent, (1, 2));
    let evolution = screen(SkillEvolution);
    ctx.screen = &evolution;
    ctx.skill_list.evolution.insert(19);
    ctx.skill_list.evolution_select_tap = Some((5, 6));
    tapped(router.decide(&ctx).intent, (5, 6));
    ctx.skill_list.evolution_confirm = Some(([19].into(), (6, 7)));
    spent(
        router.decide(&ctx).intent,
        PurchaseSkill,
        "evolve-19",
        (6, 7),
    );
    ctx.screen = &lobby;
    assert!(matches!(
        router.decide(&ctx).intent,
        ActionIntent::Wait { .. }
    ));
}

#[test]
fn watchdog_tracks_subpage_and_skill_pt_progress_but_stalls_when_unchanged() {
    let (g, mut cfg) = (game(Uaf), AppConfig::default());
    cfg.ops.auto_relaunch_game = false;
    let (rr, unk, sp) = (screen(RaceResult), screen(Unknown), screen(SkillPurchase));
    let mut router = router();

    for (now_ms, subpage) in [(5, Some(u16::MAX)), (20, Some(1)), (35, Some(2))] {
        let mut ctx = ScenarioContext::new(&g, &rr, &cfg, now_ms);
        ctx.scene_subpage = subpage;
        ctx.flow_input.continue_button = Some((4, 5));
        let d = router.decide(&ctx);
        assert_eq!(d.stall.level, StallLevel::Healthy, "subpage={subpage:?} at {now_ms}");
        tapped(d.intent, (4, 5));
    }

    let cut = router.decide(&ScenarioContext::new(&g, &unk, &cfg, 55));
    assert_eq!(cut.stall.level, StallLevel::Major);
    assert!(matches!(cut.intent, ActionIntent::Wait { .. }));

    let mut stuck = ScenarioContext::new(&g, &rr, &cfg, 70);
    stuck.scene_subpage = Some(2);
    stuck.flow_input.continue_button = Some((4, 5));
    let stuck_dec = router.decide(&stuck);
    assert_eq!(stuck_dec.stall.level, StallLevel::Critical);
    assert!(matches!(stuck_dec.intent, ActionIntent::Stop { .. }));

    let mut sp_router = ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(10, 20, 30, 0));
    let mut sp_game = CommittedSnapshot { skill_pt: 500, ..g.clone() };
    assert_eq!(sp_router.decide(&ScenarioContext::new(&sp_game, &sp, &cfg, 5)).stall.level, StallLevel::Healthy);
    sp_game.skill_pt = 350;
    assert_eq!(sp_router.decide(&ScenarioContext::new(&sp_game, &sp, &cfg, 25)).stall.level, StallLevel::Healthy);
    let sp_stuck = sp_router.decide(&ScenarioContext::new(&sp_game, &sp, &cfg, 60));
    assert_eq!(sp_stuck.stall.level, StallLevel::Critical);
    assert!(matches!(sp_stuck.intent, ActionIntent::Stop { .. }));
}

#[test]
fn end_hub_opens_skill_shop_then_confirms_completion_after_finish() {
    let (mut g, s, cfg) = (CommittedSnapshot { turn: 78, skill_pt: 2600, ..game(Uaf) }, screen(SkillPurchase), AppConfig::default());
    let mut router = router();
    let mut ctx = ScenarioContext::new(&g, &s, &cfg, 5);
    ctx.skill_list.open = Some((300, 3200));
    ctx.flow_input.continue_button = Some((1500, 3200));
    tapped(router.decide(&ctx).intent, (300, 3200));

    let mut list_ctx = ScenarioContext::new(&g, &s, &cfg, 10);
    list_ctx.flow_input.skills = Some(flow::SkillScreen {
        purchase_path: &[],
        purchased: &[],
        offers: &[],
        finish: (180, 3680),
    });
    tapped(router.decide(&list_ctx).intent, (180, 3680));

    g.skill_pt = 400;
    let mut back_ctx = ScenarioContext::new(&g, &s, &cfg, 15);
    back_ctx.skill_list.open = Some((300, 3200));
    back_ctx.flow_input.continue_button = Some((1500, 3200));
    tapped(router.decide(&back_ctx).intent, (1500, 3200));

    let mut end_confirm_ctx = ScenarioContext::new(&g, &s, &cfg, 20);
    end_confirm_ctx.flow_input.dismiss_notice = Some((540, 2750));
    end_confirm_ctx.flow_input.continue_button = Some((1560, 2750));
    end_confirm_ctx.skill_list.career_completion = end_confirm_ctx.flow_input.continue_button;
    tapped(router.decide(&end_confirm_ctx).intent, (1560, 2750));
}

#[test]
fn end_hub_below_min_pt_to_buy_exits_instead_of_stalling() {
    let (g, s, mut cfg) = (
        CommittedSnapshot { turn: 78, skill_pt: 80, ..game(Uaf) },
        screen(SkillPurchase),
        AppConfig::default(),
    );
    cfg.skill_prefs.min_pt_to_buy = 200;
    let mut ctx = ScenarioContext::new(&g, &s, &cfg, 0);
    ctx.skill_list.open = Some((300, 3200));
    ctx.flow_input.continue_button = Some((1500, 3200));
    tapped(action(&ctx), (1500, 3200));
}
