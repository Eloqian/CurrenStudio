use uma_core::{
    ActionIntent, AppConfig, CommitSeq, InputLease, LegacyBlueStat, LegacyFavoriteMark,
    LegacyNativeFilterConfig, LegacyRedAptitude, LegacyStarFloor, PrepConfig, ScenarioKind,
    SceneId, SnapshotIdentity, SourceEpoch, StateSource, ViewportMapper,
};
use uma_engine::{
    CommittedSnapshot, LegacyFilterModalGeometry, LegacyFilterModalObservation,
    LegacyFilterSection, LegacyFilterState, LegacyFilterTab, LegacyList,
    LegacyToggleControl, ListSwipe, ScenarioContext, ScenarioRouter,
    StallLevel, Watchdog, flow::BatchPolicy,
};
use uma_vision::ScreenSnapshot;

fn sample_game(run_id: &str) -> CommittedSnapshot {
    CommittedSnapshot {
        identity: SnapshotIdentity {
            instance_id: "test".into(),
            run_id: run_id.into(),
            source_epoch: SourceEpoch(1),
            commit_seq: CommitSeq(2),
        },
        source: StateSource::Vision,
        input_lease: InputLease::Auto,
        scenario: ScenarioKind::Uaf,
        scene: SceneId::PrepLegacy,
        turn: 1,
        max_turn: 78,
        input_rev: 1,
        vital: 100,
        mood: 3,
        skill_pt: 0,
        five_status: [100; 5],
        has_illness: false,
        conversion_phase: String::new(),
        conversion_ready: true,
        fresh: true,
        validity: Some(uma_engine::VisionObservationValidity::ALL),
    }
}

fn legacy_screen() -> ScreenSnapshot {
    ScreenSnapshot {
        frame_id: 10,
        scene: SceneId::PrepLegacy,
        stable: true,
        confidence: 1.0,
    }
}

fn router() -> ScenarioRouter {
    ScenarioRouter::new(
        BatchPolicy::default(),
        Watchdog::new(10_000, 20_000, 30_000, 0),
    )
}

fn box_ctrl(checked: bool, x: i32, y: i32) -> Option<LegacyToggleControl> {
    Some(LegacyToggleControl {
        checked,
        target: (x, y),
    })
}

#[test]
fn own_legacy_filter_resets_scrolls_selects_cake_confirms_and_rolls_back_unsent() {
    let mut r = router();
    let game = sample_game("run-own-1");
    let screen = legacy_screen();
    let cfg = AppConfig {
        prep: PrepConfig {
            legacy_self_filter: LegacyNativeFilterConfig {
                reset_before_apply: true,
                favorite_marks: vec![LegacyFavoriteMark::Cake],
                ..Default::default()
            },
            ..Default::default()
        },
        ..Default::default()
    };

    // 1. Opens filter modal on Own page.
    let mut ctx = ScenarioContext::new(&game, &screen, &cfg, 100);
    ctx.prep.legacy_list = Some(LegacyList::Own);
    ctx.prep.legacy_filter_button = Some((50, 60));
    let open = r.decide(&ctx);
    assert!(matches!(open.intent, ActionIntent::Tap { x: 50, y: 60, .. }));

    // 2. Switches to Filter tab, then taps Reset (and verifies revert_unsent).
    let mut modal = LegacyFilterModalObservation {
        active_tab: Some(LegacyFilterTab::Sort),
        active_list: Some(LegacyList::Own),
        visible_section: Some(LegacyFilterSection::TopFactors),
        filter_tab_button: Some((530, 160)),
        reset_button: Some((640, 1230)),
        confirm_button: Some((620, 1410)),
        scroll_down: Some(ListSwipe {
            from: (430, 1100),
            to: (430, 380),
            duration_ms: 280,
        }),
        ..Default::default()
    };
    ctx.prep.legacy_filter_modal = Some(modal.clone());
    assert!(matches!(
        r.decide(&ctx).intent,
        ActionIntent::Tap { x: 530, y: 160, .. }
    ));

    modal.active_tab = Some(LegacyFilterTab::Filter);
    ctx.prep.legacy_filter_modal = Some(modal.clone());
    let reset = r.decide(&ctx).intent;
    assert!(matches!(reset, ActionIntent::Tap { x: 640, y: 1230, .. }));

    // 3. After reset settles at TopFactors, scrolls down to BottomFavorites.
    let scroll_down = r.decide(&ctx).intent;
    assert!(matches!(scroll_down, ActionIntent::Swipe { .. }));

    // 4. At BottomFavorites, toggles Cake (grid index 5), then confirms.
    modal.visible_section = Some(LegacyFilterSection::BottomFavorites);
    modal.favorite_marks[LegacyFavoriteMark::Cake.grid_index()] = box_ctrl(false, 700, 730);
    ctx.prep.legacy_filter_modal = Some(modal.clone());
    assert!(matches!(
        r.decide(&ctx).intent,
        ActionIntent::Tap { x: 700, y: 730, .. }
    ));

    modal.favorite_marks[LegacyFavoriteMark::Cake.grid_index()] = box_ctrl(true, 700, 730);
    ctx.prep.legacy_filter_modal = Some(modal);
    assert!(matches!(
        r.decide(&ctx).intent,
        ActionIntent::Tap { x: 620, y: 1410, .. }
    ));

    // 5. Back on filtered roster, picks qualifying candidate without reopening filter.
    let mut pick_ctx = ScenarioContext::new(&game, &screen, &cfg, 200);
    pick_ctx.prep.legacy_list = Some(LegacyList::Own);
    pick_ctx.prep.legacy_candidates.push((220, 900));
    pick_ctx.prep.legacy_decide = Some((430, 1250));
    let pick = r.decide(&pick_ctx);
    assert!(matches!(pick.intent, ActionIntent::Tap { x: 220, y: 900, .. }));
    r.note_prep_dispatched(pick.frame_id, &pick.intent);
    pick_ctx.prep.legacy_highlight = Some(0);
    assert!(matches!(r.decide(&pick_ctx).intent, ActionIntent::Wait { .. }));
    let highlighted = ScreenSnapshot { frame_id: screen.frame_id + 1, ..screen.clone() };
    pick_ctx.screen = &highlighted;
    assert!(matches!(
        r.decide(&pick_ctx).intent,
        ActionIntent::Tap { x: 430, y: 1250, .. }
    ));
}

#[test]
fn friend_legacy_filter_sets_blue_red_and_unique_trainee_then_confirms() {
    let mut r = router();
    let game = sample_game("run-friend-1");
    let screen = legacy_screen();
    let cfg = AppConfig {
        prep: PrepConfig {
            legacy_friend_filter: LegacyNativeFilterConfig {
                reset_before_apply: true,
                blue_stats: vec![LegacyBlueStat::Power],
                blue_min_stars: LegacyStarFloor::Only3,
                red_aptitudes: vec![LegacyRedAptitude::Sprint],
                red_min_stars: LegacyStarFloor::Only3,
                unique_trainee_id: Some(105302),
                unique_include_ancestors: true,
                ..Default::default()
            },
            ..Default::default()
        },
        ..Default::default()
    };

    let mut modal = LegacyFilterModalObservation {
        active_tab: Some(LegacyFilterTab::Filter),
        active_list: Some(LegacyList::Friend),
        visible_section: Some(LegacyFilterSection::TopFactors),
        reset_button: Some((640, 1230)),
        confirm_button: Some((620, 1410)),
        scroll_down: Some(ListSwipe {
            from: (430, 1100),
            to: (430, 380),
            duration_ms: 280,
        }),
        ..Default::default()
    };
    modal.blue_stats[LegacyBlueStat::Power.index()] = box_ctrl(false, 700, 310);
    modal.blue_stars[2] = box_ctrl(false, 700, 510);
    modal.red_aptitudes[LegacyRedAptitude::Sprint.index()] = box_ctrl(false, 700, 810);
    modal.red_stars[2] = box_ctrl(false, 700, 1180);

    let mut ctx = ScenarioContext::new(&game, &screen, &cfg, 100);
    ctx.prep.legacy_list = Some(LegacyList::Friend);
    ctx.prep.legacy_filter_modal = Some(modal.clone());

    assert!(matches!(
        r.decide(&ctx).intent,
        ActionIntent::Tap { x: 640, y: 1230, .. }
    ));

    // Step through blue stat, blue 3-star, red sprint, red 3-star.
    for (expected_x, expected_y, setter) in [
        (700, 310, Box::new(|m: &mut LegacyFilterModalObservation| m.blue_stats[2].as_mut().unwrap().checked = true) as Box<dyn FnOnce(&mut LegacyFilterModalObservation)>),
        (700, 510, Box::new(|m: &mut LegacyFilterModalObservation| m.blue_stars[2].as_mut().unwrap().checked = true)),
        (700, 810, Box::new(|m: &mut LegacyFilterModalObservation| m.red_aptitudes[2].as_mut().unwrap().checked = true)),
        (700, 1180, Box::new(|m: &mut LegacyFilterModalObservation| m.red_stars[2].as_mut().unwrap().checked = true)),
    ] {
        ctx.prep.legacy_filter_modal = Some(modal.clone());
        let d = r.decide(&ctx);
        assert!(d.stall.level == StallLevel::Healthy);
        assert!(
            matches!(d.intent, ActionIntent::Tap { x, y, .. } if x == expected_x && y == expected_y),
            "expected ({expected_x},{expected_y}), got {:?}",
            d.intent
        );
        setter(&mut modal);
    }

    // Scrolls down to MiddleUnique.
    ctx.prep.legacy_filter_modal = Some(modal.clone());
    assert!(matches!(r.decide(&ctx).intent, ActionIntent::Swipe { .. }));

    // Opens unique trainee picker, selects 105302, confirms picker, toggles include_ancestors, confirms filter.
    modal.visible_section = Some(LegacyFilterSection::MiddleUnique);
    modal.unique_picker_button = Some((730, 560));
    modal.unique_include_ancestors = box_ctrl(false, 80, 740);
    ctx.prep.legacy_filter_modal = Some(modal.clone());
    assert!(matches!(
        r.decide(&ctx).intent,
        ActionIntent::Tap { x: 730, y: 560, .. }
    ));

    modal.unique_picker_open = true;
    modal.unique_target_button = Some((300, 420));
    modal.unique_picker_confirm_button = Some((600, 1300));
    ctx.prep.legacy_filter_modal = Some(modal.clone());
    assert!(matches!(
        r.decide(&ctx).intent,
        ActionIntent::Tap { x: 300, y: 420, .. }
    ));

    modal.unique_selected_trainee_id = Some(105302);
    ctx.prep.legacy_filter_modal = Some(modal.clone());
    assert!(matches!(
        r.decide(&ctx).intent,
        ActionIntent::Tap { x: 600, y: 1300, .. }
    ));

    modal.unique_picker_open = false;
    ctx.prep.legacy_filter_modal = Some(modal.clone());
    assert!(matches!(
        r.decide(&ctx).intent,
        ActionIntent::Tap { x: 80, y: 740, .. }
    ));

    modal.unique_include_ancestors = box_ctrl(true, 80, 740);
    ctx.prep.legacy_filter_modal = Some(modal);
    assert!(matches!(
        r.decide(&ctx).intent,
        ActionIntent::Tap { x: 620, y: 1410, .. }
    ));
}

#[test]
fn state_revert_unsent_rearms_reset_and_confirm() {
    let mut state = LegacyFilterState::default();
    let cfg = LegacyNativeFilterConfig {
        reset_before_apply: true,
        favorite_marks: vec![LegacyFavoriteMark::Cake],
        ..Default::default()
    };
    let mut modal = LegacyFilterModalObservation {
        active_tab: Some(LegacyFilterTab::Filter),
        visible_section: Some(LegacyFilterSection::BottomFavorites),
        reset_button: Some((640, 1230)),
        confirm_button: Some((620, 1410)),
        ..Default::default()
    };
    modal.favorite_marks[LegacyFavoriteMark::Cake.grid_index()] = box_ctrl(false, 700, 730);

    let reset = state
        .decide(LegacyList::Own, &cfg, None, Some(&modal))
        .unwrap();
    assert!(matches!(reset, ActionIntent::Tap { x: 640, y: 1230, .. }));
    state.revert_unsent(&reset);
    let retried_reset = state
        .decide(LegacyList::Own, &cfg, None, Some(&modal))
        .unwrap();
    assert!(matches!(
        retried_reset,
        ActionIntent::Tap { x: 640, y: 1230, .. }
    ));

    modal.favorite_marks[LegacyFavoriteMark::Cake.grid_index()] = box_ctrl(true, 700, 730);
    let confirm = state
        .decide(LegacyList::Own, &cfg, None, Some(&modal))
        .unwrap();
    assert!(matches!(confirm, ActionIntent::Tap { x: 620, y: 1410, .. }));
    state.revert_unsent(&confirm);
    let retried_confirm = state
        .decide(LegacyList::Own, &cfg, None, None)
        .unwrap();
    assert!(matches!(retried_confirm, ActionIntent::Wait { .. }));
}

#[test]
fn calibrated_geometry_maps_inside_bounds_across_resolutions() {
    for (w, h) in [(720, 1280), (1080, 1920), (2160, 3840)] {
        let mapper = ViewportMapper::from_size(w, h).unwrap();
        let confirm = LegacyFilterModalGeometry::to_point(
            &mapper,
            LegacyFilterModalGeometry::CONFIRM_NORM.0,
            LegacyFilterModalGeometry::CONFIRM_NORM.1,
        );
        assert!(confirm.0 > (w as i32) / 2 && confirm.0 < w as i32);
        assert!(confirm.1 > (h as i32 * 8) / 10 && confirm.1 < h as i32);
        for mark in LegacyFavoriteMark::ALL {
            let (nx, ny) = LegacyFilterModalGeometry::favorite_mark_norm(mark);
            let p = LegacyFilterModalGeometry::to_point(&mapper, nx, ny);
            assert!(p.0 > 0 && p.0 < w as i32 && p.1 > 0 && p.1 < h as i32);
        }
    }
}
