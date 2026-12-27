use uma_brain::{CatalogEvent, CatalogSkill, EventAdvisor, EventQuery, GameCatalog};
use uma_core::*;
use uma_engine::*;
use uma_vision::ObservedScrollbar;

#[test]
fn legend_runner_sort_handles_keep_desc_flip_and_timeout() {
    let mut ctrl = LegendRunnerSortController::new(2);
    ctrl.arm_for_opponent_entry(LegendRunnerSort::KeepCurrent);
    assert_eq!(ctrl.step(&LegendSortObservation { frame_id: 1, on_runner_select: true, ..Default::default() }), LegendSortDecision::ReadyToPickRunner);

    ctrl.arm_for_opponent_entry(LegendRunnerSort::EvaluationDesc);
    let mut obs = LegendSortObservation {
        frame_id: 1, on_runner_select: true, sort_button: Some((1, 1)), modal_confirm_button: Some((2, 2)),
        evaluation_option: Some((3, 3)), order_toggle_button: Some((4, 4)), ..Default::default()
    };
    assert!(matches!(ctrl.step(&obs), LegendSortDecision::Act(ActionIntent::Tap { x: 1, y: 1, .. })));
    obs.frame_id = 2; obs.modal_open = true;
    assert!(matches!(ctrl.step(&obs), LegendSortDecision::Act(ActionIntent::Tap { x: 3, y: 3, .. })));
    obs.frame_id = 3; obs.evaluation_selected = true;
    assert!(matches!(ctrl.step(&obs), LegendSortDecision::Act(ActionIntent::Tap { x: 2, y: 2, .. })));
    obs.frame_id = 4; obs.modal_open = false; obs.current_order = SortOrder::Ascending;
    assert!(matches!(ctrl.step(&obs), LegendSortDecision::Act(ActionIntent::Tap { x: 4, y: 4, .. })));
    obs.frame_id = 5; obs.current_order = SortOrder::Descending;
    assert_eq!(ctrl.step(&obs), LegendSortDecision::ReadyToPickRunner);

    // Timeout returns Failed instead of ReadyToPickRunner (never blind-picks).
    ctrl.arm_for_opponent_entry(LegendRunnerSort::EvaluationDesc);
    for f in 10..12 {
        assert!(matches!(ctrl.step(&LegendSortObservation { frame_id: f, on_runner_select: true, sort_button: Some((1, 1)), ..Default::default() }), LegendSortDecision::Act(_)));
        ctrl.note_dispatched();
    }
    assert_eq!(ctrl.step(&LegendSortObservation { frame_id: 12, on_runner_select: true, sort_button: Some((1, 1)), ..Default::default() }), LegendSortDecision::Failed("legend runner sort modal timeout"));
}

#[test]
fn free_gacha_scanner_hits_on_12_and_exhausts_at_15_without_paid_confirm() {
    let mut scanner = FreeGachaScanner::default();
    for i in 1..=11u64 {
        let out = scanner.step(&FreeGachaScanObs { next_banner_button: Some((9, 9)), banner_sig: Some(i), ..Default::default() });
        assert!(matches!(out, FreeGachaOutcome::Act(ActionIntent::Tap { x: 9, y: 9, .. })));
        scanner.dispatched();
    }
    let hit = scanner.step(&FreeGachaScanObs { free_button: Some((5, 5)), draw_count: Some(1), frame_id:12, banner_sig: Some(12), ..Default::default() });
    assert!(matches!(hit, FreeGachaOutcome::Act(ActionIntent::Tap { x: 5, y: 5, .. })));

    scanner.dispatched();
    // An owned, newer confirmation requires both zero costs.
    let bad = scanner.step(&FreeGachaScanObs { frame_id:13, banner_sig:Some(12), draw_count:Some(1), confirm_ticket_cost:Some(0), confirm_dialog_open: true, confirm_says_free: true, confirm_currency_cost: Some(150), confirm_button: Some((7, 7)), ..Default::default() });
    assert!(matches!(bad, FreeGachaOutcome::Act(ActionIntent::Stop { .. })));
    let ok = scanner.step(&FreeGachaScanObs { frame_id:13, banner_sig:Some(12), draw_count:Some(1), confirm_ticket_cost:Some(0), confirm_dialog_open: true, confirm_says_free: true, confirm_currency_cost: Some(0), confirm_button: Some((7, 7)), ..Default::default() });
    assert!(matches!(ok, FreeGachaOutcome::Act(ActionIntent::Tap { x: 7, y: 7, .. })));

    scanner.reset();
    for i in 1..=15u64 {
        assert!(matches!(scanner.step(&FreeGachaScanObs { next_banner_button: Some((9, 9)), banner_sig: Some(i), ..Default::default() }), FreeGachaOutcome::Act(_)));
        scanner.dispatched();
    }
    assert_eq!(scanner.step(&FreeGachaScanObs { next_banner_button: Some((9, 9)), banner_sig: Some(16), ..Default::default() }), FreeGachaOutcome::NotFoundOrRetryLater);
}

#[test]
fn cm_title_page_and_daily_helpers() {
    assert!(!should_use_parfait(ParfaitPolicy::Always, ParfaitObs { has_parfait_stock: false, ..Default::default() }));
    assert!(should_use_parfait(ParfaitPolicy::BoostOrGift, ParfaitObs { has_parfait_stock: true, opponent_has_gift: true, boost_chance_active: false }));

    let dcfg = DailyTaskConfig {
        claim_presents: true,
        claim_missions: false,
        ..Default::default()
    };
    let mut pm = PresentsMissionsTracker::from_config(&dcfg);
    assert!(!pm.is_complete() && pm.missions_done);
    pm.record_presents_claimed();
    assert!(pm.is_complete());

    assert!(shop_offer_within_budget(50, 100, Some(50), Some(150)));
    assert!(!shop_offer_within_budget(51, 100, Some(50), Some(150)));
    assert!(!shop_offer_within_budget(50, 110, Some(50), Some(150)));

    assert_eq!(can_submit_club_request(Some(false), false, None, 10), ClubRequestDecision::NoClub);
    assert!(matches!(can_submit_club_request(Some(true), false, Some(100), 1000), ClubRequestDecision::Cooldown { .. }));
    assert_eq!(can_submit_club_request(Some(true), false, Some(0), CLUB_REQUEST_COOLDOWN_MS), ClubRequestDecision::Submit);
}

#[test]
fn side_story_carrot_branch_and_scrollbar_safety() {
    let cfg = SideStoryConfig { carrot_confirm_max_retries: 2, consecutive_carrot_hit_threshold: 2, ..Default::default() };
    let mut sc = SideStoryScanner::new(&cfg);
    let entries = [
        SideStoryEntry { target: (1, 1), has_unclaimed_carrot: false, unread: true, locked: false },
        SideStoryEntry { target: (2, 2), has_unclaimed_carrot: true, unread: false, locked: false },
    ];
    let mut f = 1;
    for _ in 0..3 {
        let obs = SideStoryObs { frame_id: f, entries: &entries, confirm_modal_button: None, scrollbar: ObservedScrollbar::default(), content_sig: Some(f), scroll_down: None, terminal: None };
        let SideStoryOutcome::Act(open) = sc.step(&obs) else { panic!("missing offered story") };
        assert!(matches!(open, ActionIntent::Tap { x: 2, y: 2, .. }));
        sc.note_dispatched(&open);
        f += 1;
        let conf = SideStoryObs { frame_id: f, entries: &[], confirm_modal_button: Some((8, 8)), scrollbar: ObservedScrollbar::default(), content_sig: Some(f), scroll_down: None, terminal: None };
        let SideStoryOutcome::Act(confirm) = sc.step(&conf) else { panic!("missing confirmation") };
        assert!(matches!(confirm, ActionIntent::Tap { x: 8, y: 8, .. }));
        sc.note_dispatched(&confirm);
        f += 1;
    }
    assert!(sc.carrot_pass_marked());

    // Scrollbar at bottom stops immediately without infinite scrolling.
    let bot = SideStoryObs { frame_id: f, entries: &[], confirm_modal_button: None, scrollbar: ObservedScrollbar { has_bar: true, at_top: false, at_bottom: true, thumb_y_norm: Some(0.99) }, content_sig: Some(9), scroll_down: Some(ScrollGesture { from: (5, 8), to: (5, 2), duration_ms: 200 }), terminal: None };
    assert_eq!(sc.step(&bot), SideStoryOutcome::ReachedBottom);
}

#[test]
fn ops_and_ocr_integration() {
    let mut lim = AlertRateLimiter::default();
    assert!(lim.should_send("cn:a", ExtendedAlertTopic::NoClub, 1000, DEFAULT_ALERT_COOLDOWN_MS));
    assert!(!lim.should_send("cn:a", ExtendedAlertTopic::NoClub, 2000, DEFAULT_ALERT_COOLDOWN_MS));
    assert!(lim.should_send("cn:a", ExtendedAlertTopic::NoClub, 1000 + DEFAULT_ALERT_COOLDOWN_MS, DEFAULT_ALERT_COOLDOWN_MS));

    let summary = format_run_summary(&RunSummaryInput { scenario_label: "L'Arc".into(), stats: [Some(1200), None, Some(900), Some(600), Some(1000)], succeeded: true, ..Default::default() });
    assert!(summary.contains("五维：速度 1200、耐力 未读到、力量 900、毅力 600、智力 1000"), "{summary}");



    let rec = recommend_stat_targets_from_deck(&[
        SupportCardBrief { card_type: 0, rarity: 3, limit_break: 4 },
        SupportCardBrief { card_type: 0, rarity: 3, limit_break: 4 },
        SupportCardBrief { card_type: 5, rarity: 3, limit_break: 4 },
    ]);
    assert!(rec[0] > rec[1] && rec.iter().all(|&v| v % 100 == 0));

    // CN OCR normalization via uma_vision & GameCatalog, plus EventRewardMode.
    assert_eq!(uma_vision::normalize_cn_skill_ocr("率先发"), "率先发力");
    assert_eq!(uma_vision::normalize_cn_event_title_ocr("运☆幸福"), "开运☆你也会幸福");
    let skill = CatalogSkill { id: 201, name: "率先发力".into(), group_id: 20, rarity: 1, rate: 1, grade: 100, cost: 120, display_order: 1, category: 0 };
    let ev: CatalogEvent = serde_json::from_str(r#"{"id":500,"name":"开运☆你也会幸福","trigger":"t","choices":[[{"option":"1","stats":[10,0,0,0,0],"stats_sum":10,"skill_names":["率先发力"],"has_skill_hint":true}],
            [{"option":"2","stats":[10,0,0,0,0],"stats_sum":10}]]}"#).unwrap();
    let other_ev: CatalogEvent = serde_json::from_str(r#"{"id":501,"name":"运动幸福日","trigger":"t","choices":[[{"option":"1","stats":[5,0,0,0,0],"stats_sum":5}]]}"#).unwrap();
    let cat = GameCatalog::from_parts(vec![ev, other_ev], vec![skill]);
    assert_eq!(cat.find_skill_by_ocr("先发力", true).unwrap().id, 201);
    // Closer real event is NOT shadowed by fallback.
    assert_eq!(cat.find_event_candidates("运动幸福日")[0].id, 501);
    // Distant OCR glitch triggers fallback to 开运☆你也会幸福.
    assert_eq!(cat.find_event_candidates("运★你也会")[0].id, 500);
    // SmartAvoidSkills picks option 1 (no skill hint); AlwaysSecond never selects 1 on single choice.
    let q_ev = EventQuery { title_ocr: Some("运★你也会".into()), available_choices: vec![0, 1], ..Default::default() };
    assert_eq!(EventAdvisor::advise_with_mode(&cat, &q_ev, &[], &EventChoiceConfig::default(), EventRewardMode::SmartAvoidSkills).select_index, Some(1));
    let q_one = EventQuery { available_choices: vec![0], ..Default::default() };
    let one = EventAdvisor::advise_observed(
        &cat, &q_one, &[], &EventChoiceConfig::default(), EventRewardMode::AlwaysSecond,
        uma_brain::event_advisor::ObservedEvent { row_count: Some(1), ..Default::default() },
    );
    assert_eq!(one.select_index, Some(0));
}

#[test]
fn standalone_flow_hooks_and_scanner_edge_cases() {
    // Missing order toggle button must not prematurely fail the flip.
    let mut sort = LegendRunnerSortController::new(3);
    sort.arm_for_opponent_entry(LegendRunnerSort::EvaluationDesc);
    let mut s_obs = LegendSortObservation { frame_id: 1, on_runner_select: true, modal_open: true, modal_confirm_button: Some((2, 2)), evaluation_selected: true, ..Default::default() };
    let _ = sort.step(&s_obs);
    s_obs.frame_id = 2; s_obs.modal_open = false; s_obs.current_order = SortOrder::Ascending;
    assert!(matches!(sort.step(&s_obs), LegendSortDecision::Act(ActionIntent::Wait { .. })));
    s_obs.frame_id = 3; s_obs.order_toggle_button = Some((4, 4));
    assert!(matches!(sort.step(&s_obs), LegendSortDecision::Act(ActionIntent::Tap { x: 4, y: 4, .. })));

    // Missing next_banner_button must neither burn a scan nor deadlock on the same signature.
    let mut g = FreeGachaScanner::new(2);
    assert!(matches!(g.step(&FreeGachaScanObs { banner_sig: Some(7), ..Default::default() }), FreeGachaOutcome::Act(ActionIntent::Wait { .. })));
    assert_eq!(g.scans(), 0);
    assert!(matches!(g.step(&FreeGachaScanObs { banner_sig: Some(7), next_banner_button: Some((9, 9)), ..Default::default() }), FreeGachaOutcome::Act(ActionIntent::Tap { x: 9, y: 9, .. })));
    assert_eq!(g.scans(), 1);
    g.dispatched();
    assert_eq!(g.scans(), 1);

    // Ambiguous 2-match fuzzy lookup must return empty, NOT hijack to 开运☆你也会幸福.
    let ev_target: CatalogEvent = serde_json::from_str(r#"{"id":600,"name":"开运☆你也会幸福","trigger":"t","choices":[]}"#).unwrap();
    let ev_a: CatalogEvent = serde_json::from_str(r#"{"id":601,"name":"开运幸福甲","trigger":"t","choices":[]}"#).unwrap();
    let ev_b: CatalogEvent = serde_json::from_str(r#"{"id":602,"name":"开运幸福乙","trigger":"t","choices":[]}"#).unwrap();
    let cat2 = GameCatalog::from_parts(vec![ev_target, ev_a, ev_b], vec![]);
    assert!(cat2.find_event_candidates("开运幸福丙").is_empty());

    // Two consecutive side-story misses reset the local carrot hit streak.
    let cfg = SideStoryConfig { consecutive_carrot_hit_threshold: 2, ..Default::default() };
    let mut ss = SideStoryScanner::new(&cfg);
    let hit = [SideStoryEntry { target: (2, 2), has_unclaimed_carrot: true, unread: false, locked: false }];
    let mut obs = SideStoryObs {
        frame_id: 1, entries: &hit, confirm_modal_button: None,
        scrollbar: ObservedScrollbar { has_bar: true, at_top: true, at_bottom: false, thumb_y_norm: Some(0.0) },
        content_sig: Some(1), scroll_down: Some(ScrollGesture { from: (5, 8), to: (5, 2), duration_ms: 200 }), terminal: None,
    };
    for f in 1..=4 {
        obs.frame_id = f;
        obs.content_sig = Some(f);
        obs.confirm_modal_button = (f == 2).then_some((8, 8));
        if f > 1 { obs.entries = &[]; }
        let SideStoryOutcome::Act(action) = ss.step(&obs) else { panic!("missing story control") };
        ss.note_dispatched(&action);
        if f <= 3 { assert_eq!(ss.local_carrot_hits(), 1); }
    }
    assert_eq!(ss.local_carrot_hits(), 0);
}
