use super::*;
use crate::follow::FollowPhase;

#[test]
fn manual_follow_observes_every_page_without_contact_or_receipts() {
    let tmp = ScratchDir::new();
    let svc = EngineService::new(AppConfig::default());
    let dev = Arc::new(CountingDevice::default());
    let ledger = tmp.0.join("ledger.jsonl");
    svc.attach_device(dev.clone(), &ledger).unwrap();
    svc.capture_state.write().unwrap().connected = true;
    svc.set_input_lease(InputLease::Auto);
    svc.set_follow_enabled(true).unwrap();
    let generation = svc.handoff_generation();
    let hook = svc.settled_hook_with_hint();
    let seen = Arc::new(AtomicUsize::new(0));
    let observations = seen.clone();
    svc.set_frame_observer(Some(Arc::new(move |_, _, _, scene| {
        observations.fetch_add(1, Ordering::Relaxed);
        ObservedControls {
            hud_turn: matches!(scene, SceneId::Training | SceneId::CultivationLobby).then(|| {
                uma_vision::VisionTurnObservation {
                    turn: Some(12),
                    ..Default::default()
                }
            }),
            continue_button: Some((12, 8)),
            training_entry: Some((12, 12)),
            skill_open: (scene != SceneId::SkillPurchase).then_some((4, 8)),
            choice_buttons: vec![(0, (8, 14))],
            paid_race: Some(true),
            ..Default::default()
        }
    })));
    for (index, scene) in [
        SceneId::CultivationLobby,
        SceneId::Training,
        SceneId::EventChoice,
        SceneId::SkillPurchase,
        SceneId::RaceResult,
        SceneId::StaminaRecovery,
        SceneId::SystemModal,
    ]
    .into_iter()
    .enumerate()
    {
        let id = 2 * index as u64 + 1;
        let hint = Some((scene, None));
        hook(&frame(id), &mapper(), SETTLED, hint, generation);
        hook(&frame(id + 1), &mapper(), SETTLED, hint, generation);
        let snap = svc.snapshot();
        assert_eq!(snap.capture.last_scene, scene);
        assert_eq!(seen.load(Ordering::Relaxed), index + 1);
        let follow = snap.follow.unwrap();
        if matches!(scene, SceneId::CultivationLobby | SceneId::Training) {
            assert_eq!(follow.phase, FollowPhase::Collecting);
            assert!(
                follow
                    .missing
                    .iter()
                    .any(|m| m.code == "deck_overview" && m.blocking)
            );
        } else if scene == SceneId::EventChoice {
            // An event without a title leaves the question open.
            assert_eq!(follow.phase, FollowPhase::Collecting);
            assert!(follow.advice.is_none() && follow.missing.iter().all(|m| m.blocking));
        } else {
            assert_eq!(follow.phase, FollowPhase::Waiting);
        }
        assert!(snap.latest_ai_advice.is_none() && snap.latest_flow_intent.is_none());
        assert!(snap.active_consumable.is_none());
        assert_eq!(snap.run_status, SessionRunStatus::Idle);
        assert_eq!(dev.taps.load(Ordering::Relaxed), 0);
        assert_eq!(dev.swipes.load(Ordering::Relaxed), 0);
        assert_eq!(dev.keys.load(Ordering::Relaxed), 0);
    }
    assert!(fs::read(&ledger).unwrap_or_default().is_empty());
    svc.set_follow_enabled(false).unwrap();
    let snap = svc.snapshot();
    assert!(snap.follow.is_none() && snap.latest_skill_plan.is_none());
}

/// A misread date on a picture that stands still would otherwise end the career on record.
#[test]
fn the_same_picture_never_proves_a_lower_turn_a_second_time() {
    let svc = EngineService::new(AppConfig::default());
    svc.capture_state.write().unwrap().connected = true;
    svc.set_follow_enabled(true).unwrap();
    let turn = Arc::new(AtomicUsize::new(25));
    let shown = turn.clone();
    svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| ObservedControls {
        hud_turn: Some(uma_vision::VisionTurnObservation { turn: Some(shown.load(Ordering::Relaxed) as u16), ..Default::default() }),
        ..Default::default()
    })));
    let look = |id, grey| {
        let picture = Frame { bytes: vec![grey; frame(id).bytes.len()].into(), ..frame(id) };
        svc.settled_hook_with_hint()(&picture, &mapper(), SETTLED, Some((SceneId::CultivationLobby, None)), svc.handoff_generation());
        let pending = svc.runtime.lock().unwrap().vision_tracker.is_pending_rewind();
        (pending, svc.snapshot().game.unwrap().turn)
    };
    assert_eq!(look(1, 10), (false, 25));
    turn.store(2, Ordering::Relaxed);
    for id in 2..6 {
        assert_eq!(look(id, 20), (true, 25));
    }
    assert_eq!(look(6, 30), (false, 2), "another picture says the same");
}

#[test]
fn prep_confirm_exposes_effectless_card_even_before_the_first_turn() {
    let svc = EngineService::new(AppConfig::default());
    svc.capture_state.write().unwrap().connected = true;
    let data = crate::runtime_tests::data_with_effectless_card();
    svc.attach_card_database(data.cards);
    svc.set_follow_enabled(true).unwrap();
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| ObservedControls {
        observed_uma_id: Some(100101),
        deck_slots: Some(std::array::from_fn(|slot| uma_vision::ObservedDeckSlot {
            slot,
            card_id: (slot == 4).then_some(crate::runtime_tests::EFFECTLESS_CARD),
            limit_break: (slot == 4).then_some(2),
            live_vector: None,
        })),
        ..Default::default()
    })));
    svc.settled_hook_with_hint()(
        &frame(1),
        &mapper(),
        SETTLED,
        Some((SceneId::PrepConfirm, None)),
        svc.handoff_generation(),
    );
    let snap = svc.snapshot();
    let follow = snap.follow.unwrap();
    assert_eq!(follow.phase, FollowPhase::Waiting);
    assert!(
        follow
            .missing
            .iter()
            .any(|m| m.code == "support_card_effects" && m.slot == Some(4) && m.blocking)
    );
    assert_eq!(
        snap.vision_parity.unwrap().missing_cards,
        [uma_brain::uaf_input::MissingCard {
            card_id: crate::runtime_tests::EFFECTLESS_CARD,
            limit_break: 2,
        }]
    );
}

#[test]
fn following_the_parents_page_carries_blue_factors_into_the_first_recommendation() {
    let svc = EngineService::new(AppConfig::default());
    svc.capture_state.write().unwrap().connected = true;
    svc.set_follow_enabled(true).unwrap();
    let stars = [3, 1, 4, 2, 0];
    svc.set_frame_observer(Some(Arc::new(move |_, _, _, scene| ObservedControls {
        prep_legacy_blue: (scene == SceneId::PrepLegacy).then_some(stars),
        hud_turn: (scene == SceneId::CultivationLobby).then(|| uma_vision::VisionTurnObservation {
            turn: Some(1), ..Default::default()
        }),
        ..Default::default()
    })));
    let hook = svc.settled_hook_with_hint();
    for (id, scene) in [(1, SceneId::PrepLegacy), (2, SceneId::CultivationLobby)] {
        hook(&frame(id), &mapper(), SETTLED, Some((scene, None)), svc.handoff_generation());
    }
    let snap = svc.snapshot();
    assert_eq!(snap.run_status, SessionRunStatus::Idle);
    let status = snap.follow.unwrap();
    assert_eq!(status.phase, FollowPhase::Collecting);
    assert!(!status.missing.iter().any(|item| item.code == "blue_factors"));
    assert!(snap.latest_flow_intent.is_none());
    let rt = svc.runtime.lock().unwrap();
    let (input, _) = rt.vision_tracker.assemble_uaf_input(&Default::default(), None, None, Default::default()).unwrap();
    assert_eq!(input.zhong_ma_blue, Some([3, 1, 4, 2, 0]));
}

#[test]
fn an_account_read_while_following_owns_or_blocks_the_next_daily_run() {
    let tmp = ScratchDir::new();
    let svc = EngineService::new(AppConfig::default());
    let dev = Arc::new(CountingDevice::default());
    svc.attach_device(dev.clone(), &tmp.0.join("ledger.jsonl")).unwrap();
    svc.set_config_path(tmp.0.join("config.json"));
    svc.capture_state.write().unwrap().connected = true;
    let seen = Arc::new(Mutex::new(Some("first")));
    let shown = seen.clone();
    svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| {
        let mut controls = ObservedControls::default();
        controls.parity.account_id = shown.lock().unwrap().map(str::to_owned);
        controls
    })));
    let show = |id: u64, scene, account| {
        *seen.lock().unwrap() = account;
        svc.settled_hook_with_hint()(
            &frame(id), &mapper(), SETTLED, Some((scene, None)), svc.handoff_generation(),
        );
    };
    svc.set_follow_enabled(true).unwrap();
    // Following reuses the last reading of an unchanged picture, so each page differs.
    show(1, SceneId::Home, Some("first"));
    {
        let rt = svc.runtime.lock().unwrap();
        assert_eq!(rt.account_id.as_deref(), Some("first"));
        assert!(rt.daily_store.is_some());
    }
    show(2, SceneId::TitleStart, Some("second"));
    show(3, SceneId::Home, None);
    svc.start_daily_suite(Some(uma_core::DailyTaskConfig { team_trials: true, ..Default::default() })).unwrap();
    show(4, SceneId::Home, None);
    let blocked = |svc: &EngineService| matches!(svc.snapshot().run_status,
        SessionRunStatus::Paused { reason, .. } if reason == "verified account changed; stop and review the session");
    assert!(blocked(&svc));
    // Resuming is the user's review. Reading the verified ID again needs none.
    show(5, SceneId::TitleStart, Some("second"));
    show(6, SceneId::TitleStart, Some("first"));
    svc.try_set_run_status(SessionRunStatus::Running).unwrap();
    show(7, SceneId::Home, None);
    assert_eq!(svc.snapshot().run_status, SessionRunStatus::Running);
    assert_eq!(svc.runtime.lock().unwrap().account_id.as_deref(), Some("first"));
}

/// Recorded on 25 December, turn 41: every training had been viewed in follow mode, and the
/// automatic career that took over in the lobby stopped without an input.
#[test]
fn trainings_viewed_while_following_still_count_in_the_lobby() {
    use uma_brain::TrainingRestriction::Unrestricted;
    let svc = EngineService::new(AppConfig::default());
    svc.capture_state.write().unwrap().connected = true;
    svc.set_follow_enabled(true).unwrap();
    svc.set_frame_observer(Some(Arc::new(|_, _, _, scene| ObservedControls {
        hud_turn: Some(uma_vision::VisionTurnObservation { turn: Some(41), ..Default::default() }),
        restriction: (scene == SceneId::Training).then_some(Unrestricted),
        ..Default::default()
    })));
    let show = |id, scene| svc.settled_hook_with_hint()(
        &frame(id), &mapper(), SETTLED, Some((scene, None)), svc.handoff_generation(),
    );
    let mask = || {
        let game = svc.committer.read().unwrap().latest().cloned().unwrap();
        assert_eq!(game.turn, 41);
        svc.runtime.lock().unwrap().vision_tracker.turn_bundle(&game).unwrap().restriction
    };
    show(1, SceneId::CultivationLobby);
    assert_eq!(mask(), None);
    show(2, SceneId::Training);
    svc.set_follow_enabled(false).unwrap();
    show(3, SceneId::CultivationLobby);
    assert_eq!(mask(), Some(Unrestricted));
}

/// Recorded on 26 December, turn 43: a story picture after the training looked like the card of
/// another training, and what the turn was used for was lost.
#[test]
fn a_picture_after_the_training_page_does_not_change_what_was_trained() {
    use crate::runtime_loop::burst::tests::{mapper, picture, session};
    let (svc, ..) = session(5);
    svc.set_run_status(SessionRunStatus::Idle);
    svc.capture_state.write().unwrap().connected = true;
    svc.set_follow_enabled(true).unwrap();
    svc.set_frame_observer(Some(Arc::new(|_, _, _, scene| ObservedControls {
        hud_turn: (scene == SceneId::Training).then(|| uma_vision::VisionTurnObservation { turn: Some(5), ..Default::default() }),
        selected_training: (scene == SceneId::Training).then_some(1),
        ..Default::default()
    })));
    let show = |slot, scene| {
        svc.runtime_bridge().observe_follow(
            &picture(Some(slot), true), &mapper(), true, Some((scene, None)), svc.handoff_generation(), &AppConfig::default(), None,
        );
        svc.runtime.lock().unwrap().follow.as_ref().unwrap().played_training()
    };
    show(1, SceneId::Training);
    assert_eq!(show(1, SceneId::Training), Some(1));
    // The player turns to another training and starts it before the page stands still.
    assert_eq!(show(2, SceneId::Unknown), Some(2));
    // On turns 30 and 49 the animation matched another title bar after the cards were gone.
    svc.capture_state.write().unwrap().last_scene = SceneId::Training;
    svc.runtime_bridge().observe_follow(
        &picture(Some(3), false), &mapper(), true, Some((SceneId::Unknown, None)), svc.handoff_generation(), &AppConfig::default(), None,
    );
    assert_eq!(svc.runtime.lock().unwrap().follow.as_ref().unwrap().played_training(), Some(2));
    svc.capture_state.write().unwrap().last_scene = SceneId::Unknown;
    assert_eq!(show(4, SceneId::Unknown), Some(2));
}

/// The page slides for a moment after a tap, and the old hint must not ask for the same tap again.
#[test]
fn a_hint_is_withdrawn_when_its_training_is_or_may_be_selected() {
    use crate::runtime_loop::burst::tests::{mapper, picture, session};
    let (svc, ..) = session(5);
    svc.set_run_status(SessionRunStatus::Idle);
    svc.capture_state.write().unwrap().connected = true;
    svc.set_follow_enabled(true).unwrap();
    svc.capture_state.write().unwrap().last_scene = SceneId::Training;
    let after = |shown| {
        svc.runtime_views.write().unwrap().follow = Some(crate::follow::FollowStatus {
            next: Some(crate::follow::FollowStep { code: "view_training".into(), slot: Some(3) }), ..Default::default()
        });
        svc.runtime.lock().unwrap().follow.as_mut().unwrap().seen_ms = Some(u64::MAX);
        svc.runtime_bridge().observe_follow(
            &picture(shown, false), &mapper(), false, Some((SceneId::Training, None)), svc.handoff_generation(), &AppConfig::default(), None,
        );
        svc.runtime_views.read().unwrap().follow.as_ref().unwrap().next.clone().map(|next| (next.code, next.slot))
    };
    assert_eq!(after(Some(3)), Some(("hold".into(), Some(3))));
    assert_eq!(after(None), Some(("hold".into(), None)));
    assert_eq!(after(Some(1)), Some(("view_training".into(), Some(3))));
}

#[test]
fn an_automatic_preview_deferred_before_handoff_is_open_in_follow() {
    use crate::vision_sweep::VisionTrainingSweeper;
    use uma_brain::TrainingRestriction::Unrestricted;
    let (svc, taps, _ledger) = crate::runtime_loop::burst::tests::session(26);
    svc.capture_state.write().unwrap().connected = true;
    let game = svc.committer.read().unwrap().latest().unwrap().clone();
    let id = &game.identity;
    let mut controls = ObservedControls {
        restriction: Some(Unrestricted), selected_training: Some(1),
        hud_turn: Some(uma_vision::VisionTurnObservation { turn: Some(26), ..Default::default() }),
        ..Default::default()
    };
    {
        let mut rt = svc.runtime.lock().unwrap();
        let v = &mut rt.vision_tracker;
        v.observe_frame(&id.instance_id, id.source_epoch, &id.run_id, game.scenario, SceneId::Training, &controls);
        v.record_swept_tile(0, uma_vision::ObservedTileDetail {
            slot: 0, stat_gains: [Some(9); 5], skill_pt_gain: Some(3), fail_rate: Some(0),
            vital_delta_pct: Some(-8.), ..Default::default()
        }, None, Default::default());
        let mut sweep = VisionTrainingSweeper::default();
        for ms in [100, 5300] {
            sweep.step(&game, SceneId::Training, ms, ms, &controls, v, Default::default());
        }
        let b = v.bundle.as_ref().unwrap();
        assert_eq!(b.unread_mask, 2);
        assert_eq!(b.target_mask, 31);
        assert_eq!(b.pending_previews(), 28);
    }
    svc.set_run_status(SessionRunStatus::Idle);
    svc.set_follow_enabled(true).unwrap();
    controls.selected_tile_detail = Some(uma_vision::ObservedTileDetail {
        slot: 1, stat_gains: [Some(4); 5], skill_pt_gain: Some(7), fail_rate: Some(0),
        vital_delta_pct: Some(-10.), ..Default::default()
    });
    let mut rt = svc.runtime.lock().unwrap();
    rt.vision_tracker.observe_frame(&id.instance_id, id.source_epoch, &id.run_id, game.scenario, SceneId::Training, &controls);
    crate::follow::collect_training(&mut rt, SceneId::Training, &controls);
    let b = rt.vision_tracker.bundle.as_ref().unwrap();
    assert_eq!((b.target_mask, b.unread_mask, b.swept_mask), (31, 0, 3));
    assert_eq!(b.tiles[0].as_ref().unwrap().skill_pt_gain, Some(3));
    assert_eq!(b.tiles[1].as_ref().unwrap().skill_pt_gain, Some(7));
    assert_eq!(taps.inputs(), 0);
}

#[test]
fn details_scroll_hints_are_withdrawn_during_list_motion() {
    let svc = EngineService::new(AppConfig::default());
    svc.capture_state.write().unwrap().connected = true;
    svc.set_follow_enabled(true).unwrap();
    svc.capture_state.write().unwrap().last_scene = SceneId::SystemModal;
    for code in ["scroll_down", "scroll_up"] {
        svc.runtime_views.write().unwrap().follow = Some(crate::follow::FollowStatus {
            next: Some(crate::follow::FollowStep { code: code.into(), slot: None }), ..Default::default()
        });
        svc.runtime.lock().unwrap().follow.as_mut().unwrap().seen_ms = Some(100);
        svc.runtime_bridge().observe_follow(
            &frame(2), &mapper(), false, Some((SceneId::SystemModal, None)), svc.handoff_generation(), &AppConfig::default(), None,
        );
        let next = svc.snapshot().follow.unwrap().next.unwrap();
        assert_eq!((next.code.as_str(), next.slot), ("hold", None));
    }
}
