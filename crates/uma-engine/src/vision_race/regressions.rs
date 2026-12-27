use super::*;
use uma_brain::RaceGrade;
use uma_vision::race_list_scan::RaceConfirmKind;

struct Replay {
    ctrl: VisionRaceController,
    game: crate::CommittedSnapshot,
    cfg: AppConfig,
    catalog: GameCatalog,
    router: ScenarioRouter,
    frame: Frame,
    mapper: ViewportMapper,
}

impl Replay {
    fn new() -> Self {
        let mut p = proposal("scan");
        p.scenario = ScenarioKind::Uaf;
        p.turn = 37;
        let game = crate::StateCommitter::new("test", StateSource::Vision)
            .commit(p)
            .unwrap();
        let mut catalog = GameCatalog::default();
        catalog.set_races_for_test(
            ["alpha", "beta", "gamma"]
                .into_iter()
                .enumerate()
                .map(|(i, name)| uma_brain::CatalogRaceCourse {
                    name: name.into(),
                    id: 10 + i as u32,
                    distance: 1600,
                    surface: "turf".into(),
                    turns: vec![if name == "gamma" { 37 } else { 36 }],
                    ..Default::default()
                })
                .collect(),
        );
        let (frame, mapper) = mk_frame(0);
        Self {
            ctrl: VisionRaceController::default(),
            game,
            catalog,
            frame,
            mapper,
            router: ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0)),
            cfg: AppConfig::default(),
        }
    }

    fn observe(&mut self, scene: SceneId, controls: ObservedControls) -> Option<ActionIntent> {
        self.frame.frame_id += 1;
        let mut scr = screen(scene);
        scr.frame_id = self.frame.frame_id;
        let now = scr.frame_id * 500;
        let mut ctx = ScenarioContext::new(&self.game, &scr, &self.cfg, now);
        ctx.goal_fan_urgency = controls.goal_fan_urgency;
        self.ctrl
            .drive(
                &self.frame,
                &self.mapper,
                &mut self.router,
                &ctx,
                &controls,
                Some(&self.catalog),
                now,
            )
            .map(|(action, _)| action)
    }

    fn send(&mut self, intent: &ActionIntent) {
        self.ctrl
            .note_dispatched(self.frame.frame_id, self.frame.frame_id * 500, intent);
    }

    fn list(&mut self, list: ObservedRaceList) -> ActionIntent {
        self.observe(
            SceneId::RaceEntry,
            ObservedControls {
                race_list: Some(list),
                paid_race: Some(false),
                ..Default::default()
            },
        )
        .unwrap()
    }

    fn swipe(&mut self, list: ObservedRaceList, up: bool) {
        let intent = self.list(list);
        assert!(
            matches!(intent, ActionIntent::Swipe { y1, y2, .. } if (y1 < y2) == up),
            "{intent:?}"
        );
        self.send(&intent);
    }

    fn modal(&mut self, modal: RaceConfirmModal) -> ActionIntent {
        self.ctrl.confirmation = Some((self.frame.frame_id + 1, modal));
        self.observe(SceneId::SystemModal, ObservedControls::default())
            .unwrap()
    }

    fn enter(&mut self, mandatory: bool) {
        self.cfg.races.target_races_by_turn.insert(36, 10);
        let mut chosen = card("alpha");
        chosen.is_selected = true;
        chosen.is_goal = mandatory;
        let intent = self.list(mk_list(vec![chosen], mandatory));
        assert!(matches!(intent, ActionIntent::Tap { y: 1080, .. }));
        assert!(self.ctrl.active_entered_race(&self.game).is_none());
        self.send(&intent);
    }
}

fn card(name: &str) -> ObservedRaceCard {
    mk_card(name, ObservedRaceGrade::G1, 1600, "turf", false, false, 800)
}

#[test]
fn early_hit_skips_only_targets_scheduled_on_another_day() {
    let mut replay = Replay::new();
    // gamma is tomorrow. Both alpha and beta race today, alpha has priority.
    replay.cfg.races.target_races_by_turn = [(36, 10), (37, 12)].into();
    replay.swipe(mk_list(vec![card("beta")], false), false);
    let action = replay.list(mk_list(vec![card("alpha")], false));
    assert_eq!(action, tap((360, 800), "select planned race"));
}

#[test]
fn loading_inconclusive_and_swipe_limit_never_skip() {
    let mut r = Replay::new();
    for _ in 0..2 {
        assert!(matches!(
            r.list(mk_list(vec![], false)),
            ActionIntent::Wait { .. }
        ));
        assert_eq!(r.ctrl.list.coverage, ScanCoverage::Loading);
    }
    let list = mk_list(vec![card("alpha")], false);
    r.frame.bytes = vec![125; r.frame.bytes.len()].into();
    r.swipe(list.clone(), false);
    r.swipe(list.clone(), false);
    assert_eq!(r.ctrl.list.coverage, ScanCoverage::Inconclusive);
    r.cfg.races.target_races_by_turn.insert(36, 10);
    assert!(matches!(r.list(list), ActionIntent::Tap { y: 800, .. }));
    assert!(!r.ctrl.is_turn_skipped("scan", 37));

    let mut r = Replay::new();
    for index in 0..MAX_SCAN_SWIPES {
        r.swipe(mk_list(vec![card(&index.to_string())], false), false);
        std::sync::Arc::make_mut(&mut r.frame.bytes).rotate_left(720 * 4 * 30);
    }
    assert!(matches!(
        r.list(mk_list(vec![card("end")], false)),
        ActionIntent::Stop { .. }
    ));
    assert_eq!(r.ctrl.list.coverage, ScanCoverage::Incomplete);
    assert!(!r.ctrl.is_turn_skipped("scan", 37));
}

#[test]
fn complete_miss_requires_an_observed_and_dispatched_back() {
    let mut r = Replay::new();
    r.cfg.races.enable_optional_g1 = false;
    let mut list = mk_list(vec![card("alpha")], false);
    list.back_button = None;
    r.swipe(list.clone(), false);
    r.swipe(list.clone(), true);
    assert!(matches!(r.list(list.clone()), ActionIntent::Wait { .. }));
    assert_eq!(r.ctrl.list.coverage, ScanCoverage::Complete);
    assert!(!r.ctrl.is_turn_skipped("scan", 37));
    list.back_button = Some((20, 50));
    let intent = r.list(list);
    assert!(!r.ctrl.is_turn_skipped("scan", 37));
    r.send(&intent);
    assert!(r.ctrl.is_turn_skipped("scan", 37));
    assert!(!r.ctrl.is_turn_skipped("scan", 38));
}

#[test]
fn unreadable_reward_is_revisited_and_permanent_blur_or_loss_stops() {
    for (reward, restore) in [(None, true), (None, false), (Some(8000), false)] {
        let mut r = Replay::new();
        r.cfg.races.enable_fan_farming = true;
        r.cfg.races.enable_optional_g1 = true;
        let mut alpha = card("alpha");
        alpha.expected_fans = reward;
        let beta = mk_list(vec![card("beta")], false);
        r.swipe(mk_list(vec![alpha.clone()], false), false);
        r.swipe(beta.clone(), false);
        r.swipe(beta.clone(), true);
        if restore {
            alpha.expected_fans = Some(8000);
            r.swipe(mk_list(vec![alpha.clone()], false), true);
            assert!(matches!(
                r.list(mk_list(vec![alpha], false)),
                ActionIntent::Tap { y: 800, .. }
            ));
        } else {
            r.swipe(beta.clone(), false);
            let intent = r.list(beta);
            let expected = if reward.is_none() {
                "unresolved race offer"
            } else {
                "lost race target"
            };
            assert!(
                matches!(intent, ActionIntent::Stop { ref reason } if reason.contains(expected)),
                "{intent:?}"
            );
            assert!(!r.ctrl.is_turn_skipped("scan", 37));
        }
    }
}

#[test]
fn goal_header_and_lobby_urgency_each_override_the_global_target() {
    for (header, target) in [(Some(200), 0), (Some(200), 100), (None, 6000)] {
        let mut r = Replay::new();
        r.cfg.races.goal_check_lead_turns = 4;
        r.cfg.races.enable_fan_farming = false;
        r.cfg.races.target_fans = target;
        if header.is_none() {
            r.observe(
                SceneId::CultivationLobby,
                ObservedControls {
                    goal_fan_urgency: Some((4, 1200)),
                    ..Default::default()
                },
            );
        }
        let mut beta = card("beta");
        beta.grade = Some(ObservedRaceGrade::Op);
        beta.expected_fans = Some(4900);
        beta.tap_center.1 = 945;
        let mut list = mk_list(vec![card("alpha"), beta], false);
        list.goal_fans_remaining = header;
        r.swipe(list.clone(), false);
        r.swipe(list.clone(), true);
        assert!(matches!(r.list(list), ActionIntent::Tap { y: 945, .. }));
    }
}

#[test]
fn reservation_requires_unique_eligible_offer_today_and_never_displaces_a_goal() {
    let mut r = Replay::new();
    r.cfg.races.enable_optional_g1 = false;
    let mut cards = [card("alpha"), card("beta"), card("gamma")];
    for c in &mut cards {
        c.is_reserved = true;
    }
    let rows = cards
        .each_ref()
        .map(|c| ScannedRaceEntry::read(c, 37, Some(&r.catalog)));
    let mut ctx = OfferContext::default();
    let pick = |rows: &[ScannedRaceEntry], ctx: &OfferContext<'_>| {
        choose_row(rows, &r.cfg.races, ctx).map(|row| row.and_then(|r| r.catalog_id))
    };
    assert_eq!(pick(&rows, &ctx), Ok(None));
    ctx.follow_reservations = true;
    assert_eq!(pick(&rows[2..], &ctx), Ok(None));
    assert_eq!(pick(&rows[1..], &ctx), Ok(Some(11)));
    assert_eq!(pick(&rows, &ctx), Err(OfferError::AmbiguousReservation));
    r.ctrl.follow_reservations = true;
    cards[1].is_goal = true;
    cards[1].is_reserved = false;
    cards[1].tap_center.1 = 960;
    assert!(matches!(
        r.list(mk_list(cards.into(), true)),
        ActionIntent::Tap { y: 960, .. }
    ));
}

#[test]
fn warning_requires_title_authority_and_policy_independent_of_streak() {
    let mut r = Replay::new();
    let mut modal = RaceConfirmModal {
        premium_currency: false, course: None,
            kind: RaceConfirmKind::Registration,
        displayed_title: Some("alpha".into()),
        streak: None,
        proceed: Some((4, 5)),
        cancel: Some((8, 9)),
    };
    r.observe(SceneId::CultivationLobby, ObservedControls::default());
    assert!(matches!(r.modal(modal.clone()), ActionIntent::Tap { x: 8, .. }));
    r.enter(false);
    assert!(matches!(r.modal(modal.clone()), ActionIntent::Wait { .. }));
    let confirmed = r.modal(modal.clone());
    assert!(matches!(confirmed, ActionIntent::Tap { x: 4, .. }));
    r.send(&confirmed);
    assert!(matches!(r.modal(modal.clone()), ActionIntent::Wait { .. }));
    modal.displayed_title = Some("beta".into());
    assert!(matches!(r.modal(modal.clone()), ActionIntent::Stop { .. }));
    modal.displayed_title = Some("alpha".into());
    modal.kind = RaceConfirmKind::ConsecutiveWarning;
    for streak in [None, Some(3), Some(4)] {
        modal.streak = streak;
        assert!(matches!(r.modal(modal.clone()), ActionIntent::Stop { .. }));
    }
    r.ctrl.allow_consecutive = Some(true);
    assert!(matches!(r.modal(modal.clone()), ActionIntent::Tap { x: 4, .. }));
    r.ctrl.allow_consecutive = Some(false);
    modal.cancel = None;
    assert!(matches!(r.modal(modal.clone()), ActionIntent::Stop { .. }));
    modal.cancel = Some((8, 9));
    let cancel = r.modal(modal.clone());
    assert!(matches!(cancel, ActionIntent::Tap { x: 8, .. }));
    assert!(!r.ctrl.is_turn_skipped("scan", 37));
    r.send(&cancel);
    assert!(r.ctrl.is_turn_skipped("scan", 37));
    assert!(r.ctrl.active_entered_race(&r.game).is_none());
    assert!(matches!(
        r.list(mk_list(vec![card("alpha")], false)),
        ActionIntent::Tap { y: 1210, .. }
    ));
    assert!(r.ctrl.skipped_turns.is_empty());
    let mut forced = Replay::new();
    forced.enter(true);
    forced.ctrl.allow_consecutive = Some(false);
    assert!(matches!(forced.modal(modal.clone()), ActionIntent::Wait { .. }));
    // A goal race is run even so.
    assert!(matches!(forced.modal(modal), ActionIntent::Tap { x: 4, .. }));
}

fn paddock(style: RunningStyle) -> ObservedControls {
    ObservedControls {
        paddock: Some(ObservedPaddock::PaddockView {
            current_style: style,
            front_runners: Some(2),
            change_button: (10, 11),
        }),
        paddock_navigation: Some(PaddockNavigation::GoToRace((20, 21))),
        ..Default::default()
    }
}

#[test]
fn race_identity_survives_retry_and_expires_on_scope_change() {
    let mut r = Replay::new();
    r.cfg.races.preferred_style = RunningStyle::Late;
    r.cfg.races.per_race_style_overrides.insert(10, RunningStyle::End);
    r.enter(false);
    for retry in [false, true] {
        if retry {
            for scene in [SceneId::RaceResult, SceneId::AlarmPrompt] {
                r.observe(scene, ObservedControls::default());
            }
        }
        assert_eq!(
            r.ctrl.active_entered_race(&r.game),
            Some((10, Some(ObservedRaceGrade::G1)))
        );
        assert_eq!(r.ctrl.entered_grade(&r.game, None), Some(RaceGrade::G1));
        let intent = r.observe(SceneId::RaceEntry, paddock(RunningStyle::Late));
        assert!(matches!(intent, Some(ActionIntent::Tap { x: 10, .. })));
    }
    // An unread badge falls back to the catalog, which prints a Roman numeral.
    r.ctrl.entered.as_mut().unwrap().grade = None;
    assert_eq!(r.ctrl.entered_grade(&r.game, None), None);
    let mut db = GameCatalog::default();
    db.set_races_for_test(vec![uma_brain::CatalogRaceCourse { id: 10, grade: "GⅠ".into(), ..Default::default() }]);
    assert_eq!(r.ctrl.entered_grade(&r.game, Some(&db)), Some(RaceGrade::G1));
    r.game.identity.source_epoch.0 += 1;
    assert!(r.ctrl.active_entered_race(&r.game).is_none());
    r.observe(SceneId::RaceResult, ObservedControls::default());
    r.enter(true);
    r.game.turn += 1;
    assert!(matches!(
        r.observe(SceneId::RaceEntry, paddock(RunningStyle::Late)),
        Some(ActionIntent::Tap { x: 20, .. })
    ));
}

#[test]
fn changed_policy_and_handoff_recompute_the_modal_target_before_confirmation() {
    let mut r = Replay::new();
    r.game.scenario = ScenarioKind::Uaf;
    r.game.turn = 75;
    r.cfg.races.finals_style = Some(RunningStyle::End);
    let open = r
        .observe(SceneId::RaceEntry, paddock(RunningStyle::Late))
        .unwrap();
    assert!(matches!(open, ActionIntent::Tap { x: 10, .. }));
    r.send(&open);
    let picker = |style| ObservedControls {
        paddock: Some(ObservedPaddock::StyleModal {
            selected_style: style,
            style_buttons: vec![(RunningStyle::End, (2, 2)), (RunningStyle::Pace, (3, 3))],
            confirm_button: (4, 4),
        }),
        ..Default::default()
    };
    let choose = r.observe(SceneId::RaceEntry, picker(None)).unwrap();
    r.send(&choose);
    assert!(matches!(
        r.observe(SceneId::RaceEntry, picker(Some(RunningStyle::Pace))),
        Some(ActionIntent::Wait { .. })
    ));
    r.cfg.races.finals_style = Some(RunningStyle::Pace);
    let changed = r
        .observe(SceneId::RaceEntry, picker(Some(RunningStyle::End)))
        .unwrap();
    assert!(matches!(changed, ActionIntent::Tap { x: 3, .. }));
    r.send(&changed);
    r.ctrl.clear_uncommitted();
    let confirm = r
        .observe(SceneId::RaceEntry, picker(Some(RunningStyle::Pace)))
        .unwrap();
    assert!(matches!(confirm, ActionIntent::Tap { x: 4, .. }));
    r.send(&confirm);
    assert!(matches!(
        r.observe(SceneId::RaceEntry, picker(Some(RunningStyle::Pace))),
        Some(ActionIntent::Wait { .. })
    ));
    assert!(matches!(
        r.observe(SceneId::RaceEntry, paddock(RunningStyle::Pace)),
        Some(ActionIntent::Tap { x: 20, .. })
    ));
}

#[path = "live_tests.rs"]
mod live_tests;

#[path = "dated_tests.rs"]
mod dated_tests;
