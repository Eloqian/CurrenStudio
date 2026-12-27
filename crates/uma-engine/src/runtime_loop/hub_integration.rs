//! Settled RGB frames with deterministic OCR boxes, using the production observer and executor.
use super::*;
use crate::vision_prep::tests::{b, mk};
use crate::{DefaultFrameObserver, SceneControlLayout};
use uma_vision::AnchoredRegion;

const W: u32 = 360;
const H: u32 = 640;

fn labels(svc: &EngineService, frame: &Frame, boxes: &[(&str, [f64; 4])]) {
    let rows = boxes.iter().map(|&(t, rect)| b(t, rect, W, H)).collect();
    svc.runtime.lock().unwrap().cached_ocr_frame = Some((frame.clone(), Arc::new(rows)));
}

#[test]
fn pending_return_dismisses_reward_before_exactly_one_home_settlement() {
    let tmp = ScratchDir::new();
    let mut cfg = AppConfig::default();
    cfg.policy.max_runs = 3;
    let (svc, dev) = hub_tests::session(cfg, &tmp);
    svc.set_frame_observer(Some(DefaultFrameObserver::default().attach(&svc)));
    let mapper = ViewportMapper::from_size(W, H).unwrap();
    let mut home = mk(W, H, &[([0.02, 0.12, 0.57, 0.64], [70, 158, 222, 255])]);
    svc.register_vision_reference(
        SceneId::Home,
        AnchoredRegion {
            corners: [0.0, 0.0, 1.0, 1.0],
            zone: uma_core::AnchorZone::Scale,
        },
        &home,
        &mapper,
    )
    .unwrap();
    let mut result = mk(W, H, &[([0.13, 0.86, 0.42, 0.96], [255; 4])]);
    for id in [1, 2] {
        // The dialog still shows for a moment after the tap.
        result.frame_id = id;
        labels(
            &svc,
            &result,
            &[
                ("完成养成", [0.4, 0.2, 0.6, 0.24]),
                ("返回主页", [0.2, 0.88, 0.3, 0.92]),
            ],
        );
        svc.step_observed_frame(&result, &mapper, true, id * 100);
        assert_eq!(
            *dev.tap_points.lock().unwrap(),
            [(90, 575)],
            "{:?}",
            svc.snapshot().latest_flow_intent
        );
        assert!(svc.runtime.lock().unwrap().parity.pending_return.is_some());
    }
    let mut reward = mk(W, H, &[([0.29, 0.7, 0.71, 0.9], [255; 4])]);
    reward.frame_id = 3;
    labels(
        &svc,
        &reward,
        &[
            ("领取成功", [0.35, 0.15, 0.65, 0.20]),
            ("已获得以上奖励", [0.30, 0.5, 0.70, 0.54]),
            ("关闭", [0.45, 0.75, 0.55, 0.80]),
        ],
    );
    svc.step_observed_frame(&reward, &mapper, true, 300);
    assert_eq!(
        *dev.tap_points.lock().unwrap(),
        [(90, 575), (180, 496)],
        "{:?}",
        svc.snapshot().latest_flow_intent
    );
    assert_eq!(summary_diag_count(&svc), 0);
    for id in [4, 5] {
        home.frame_id = id;
        svc.step_observed_frame(&home, &mapper, true, id * 100);
        assert_eq!(summary_diag_count(&svc), 1);
        assert!(svc.runtime.lock().unwrap().parity.pending_return.is_none());
    }
    assert_eq!(dev.taps.load(Ordering::Relaxed), 2);
}

#[test]
fn return_tap_ignored_by_the_opening_dialog_is_sent_again_and_counts_once() {
    let tmp = ScratchDir::new();
    let mut cfg = AppConfig::default();
    cfg.policy.max_runs = 2;
    let (svc, dev) = hub_tests::session(cfg, &tmp);
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| ObservedControls {
        continue_button: Some((10, 10)), ..Default::default()
    })));
    let bridge = svc.runtime_bridge();
    let dialog = Some((SceneId::RaceResult, Some(0xF001)));
    for (id, now, taps) in [(1, 1_000, 1), (2, 1_300, 1), (3, 1_900, 2), (4, 2_100, 2)] {
        bridge.step_observation_with_hint(&frame(id), &mapper(), true, None, now, dialog);
        assert_eq!(dev.taps.load(Ordering::Relaxed), taps, "frame {id}");
        assert_eq!(summary_diag_count(&svc), 0);
    }
    for id in 6..=7 {
        bridge.step_observation_with_hint(&frame(id), &mapper(), true, None, 5_000 + id, Some((SceneId::Home, None)));
        assert_eq!(summary_diag_count(&svc), 1);
    }
}

fn home_observer(svc: &EngineService) -> crate::FrameObserver {
    let layout = SceneControlLayout {
        account_id_region: Some(AnchoredRegion {
            corners: [0.0, 0.0, 1.0, 0.2],
            zone: uma_core::AnchorZone::Top,
        }),
        ..Default::default()
    };
    DefaultFrameObserver {
        layouts: [(SceneId::Home, layout)].into(),
        ..Default::default()
    }
    .attach(svc)
}

#[test]
fn cn_account_labels_preserve_leading_zeroes_and_reject_noise() {
    let svc = EngineService::new(AppConfig::default());
    let observer = home_observer(&svc);
    let f = mk(W, H, &[]);
    let m = ViewportMapper::from_size(W, H).unwrap();
    let read = |s| {
        labels(&svc, &f, &[(s, [0.1, 0.05, 0.8, 0.11])]);
        observer(&f, &m, true, SceneId::Home).parity.account_id
    };
    for text in [
        "ID: 000 000",
        "ID：000000",
        "训练员 ID：000000",
        "训练员ID 000000",
        "000000",
    ] {
        assert_eq!(read(text).as_deref(), Some("000000"));
    }
    for text in [
        "ID：00000",
        "ID: 0O00000",
        "训练员ID: ００００００",
        "Rank 000000",
    ] {
        assert_eq!(read(text), None);
    }
}

#[test]
fn home_bootstraps_daily_but_cannot_change_owner() {
    let tmp = ScratchDir::new();
    let (svc, dev) = hub_tests::session(AppConfig::default(), &tmp);
    svc.set_config_path(tmp.0.join("config.json"));
    svc.set_run_status(SessionRunStatus::Idle);
    svc.start_daily_suite(Some(uma_core::DailyTaskConfig {
        team_trials: true,
        ..Default::default()
    })).unwrap();
    svc.set_frame_observer(Some(home_observer(&svc)));
    let bridge = svc.runtime_bridge();
    let m = ViewportMapper::from_size(W, H).unwrap();
    let mut f = mk(W, H, &[]);
    let hint = Some((SceneId::Home, None));
    bridge.step_observation_with_hint(&f, &m, false, None, 50, hint);
    assert!(svc.runtime.lock().unwrap().account_id.is_none());
    f.frame_id = 2;
    bridge.step_observation_with_hint(&f, &m, true, None, 100, hint);
    let owner = {
        let rt = svc.runtime.lock().unwrap();
        assert!(rt.daily_store.is_some());
        rt.account_id.clone().unwrap()
    };
    assert_eq!(svc.snapshot().run_status, SessionRunStatus::Running);
    f.frame_id = 3;
    labels(&svc, &f, &[("训练员ID：000 000", [0.1, 0.05, 0.8, 0.11])]);
    bridge.step_observation_with_hint(&f, &m, true, None, 200, hint);
    assert!(
        matches!(svc.snapshot().latest_flow_intent, Some(ActionIntent::Stop { reason })
        if reason == "verified account changed; stop and review the session")
    );
    assert_eq!(svc.runtime.lock().unwrap().account_id.as_ref(), Some(&owner));
    assert_eq!(dev.taps.load(Ordering::Relaxed), 0);
}

#[test]
fn logo_navigation_precedes_daily_ownership_on_a_cold_start() {
    for calibrated in [false, true] {
        let tmp = ScratchDir::new();
        let (svc, dev) = hub_tests::session(AppConfig::default(), &tmp);
        svc.set_run_status(SessionRunStatus::Idle);
        svc.start_daily_suite(Some(uma_core::DailyTaskConfig {
            team_trials: true,
            ..Default::default()
        }))
        .unwrap();
        let mut observer = DefaultFrameObserver::default();
        if calibrated {
            observer
                .layouts
                .insert(SceneId::StartupLogo, SceneControlLayout::default());
        }
        svc.set_frame_observer(Some(observer.attach(&svc)));
        let bridge = svc.runtime_bridge();
        let mut frame = mk(W, H, &[]);
        let m = ViewportMapper::from_size(W, H).unwrap();
        bridge.step_observation_with_hint(&frame, &m, true, None, 100, Some((SceneId::StartupLogo, None)));
        assert_eq!(
            *dev.tap_points.lock().unwrap(),
            [(180, 320)],
            "{:?}",
            svc.snapshot().latest_flow_intent
        );
        assert!(svc.runtime.lock().unwrap().account_id.is_none());
        frame.frame_id = 2;
        bridge.step_observation_with_hint(&frame, &m, true, None, 200, Some((SceneId::Home, None)));
        assert!(svc.runtime.lock().unwrap().account_id.is_some());
    }
}

#[test]
fn training_fallback_requires_one_or_five_vivid_icons() {
    use uma_brain::TrainingRestriction;
    let cfg = AppConfig::default();
    let svc = EngineService::new(cfg);
    let region = |i| {
        let x = f64::from(i) * 0.2;
        [x, 0.72, x + 0.18, 0.82]
    };
    let rows = (0..5)
        .map(|i| uma_vision::RowBand {
            region: AnchoredRegion {
                corners: region(i),
                zone: uma_core::AnchorZone::Scale,
            },
            badges: vec![],
            selected: None,
            selected_label_region: None,
            unselected_label_region: None,
        })
        .collect();
    let layout = SceneControlLayout {
        rows,
        ..Default::default()
    };
    let observe = DefaultFrameObserver {
        layouts: [(SceneId::Training, layout)].into(),
        ..Default::default()
    }
    .attach(&svc);
    let m = ViewportMapper::from_size(W, H).unwrap();
    for (n, expected) in [
        (1, Some(TrainingRestriction::Only(4))),
        (2, None),
        (5, Some(TrainingRestriction::Unrestricted)),
    ] {
        let colors: Vec<_> = (0..5)
            .map(|i| {
                (
                    region(i),
                    if i >= 5 - n {
                        [100, 220, 30, 255]
                    } else {
                        [120, 120, 120, 255]
                    },
                )
            })
            .collect();
        let controls = observe(&mk(W, H, &colors), &m, true, SceneId::Training);
        assert_eq!(controls.restriction, expected);
    }
}

#[test]
fn session_review_accepts_no_trainer_id_only_for_the_original_device_and_scope() {
    use crate::executor::{PendingTxResolution, PendingTxReview};
    use crate::runtime_tests::{proposal, screen};
    let dir = ScratchDir::new();
    let (svc, _) = hub_tests::session(AppConfig::default(), &dir);
    let g = svc.commit_vision(proposal("run")).unwrap();
    let owner = &g.identity;
    svc.runtime
        .lock()
        .unwrap()
        .observe_account(
            None,
            10,
            true,
            Some((&owner.instance_id, owner.source_epoch)),
        )
        .unwrap();
    let page = screen(SceneId::Training);
    let action = ActionIntent::ConsumableTap {
        action_key: "turn-38-action-1".into(),
        consumable: uma_core::ConsumableKind::CommitTraining,
        x: 1,
        y: 2,
        reason: "training".into(),
    };
    let decision = crate::runtime_loop::dispatch::observed_decision(&g, &page, &action, "test");
    svc.execute_decision(&decision, &page).unwrap();
    svc.set_run_status(SessionRunStatus::Idle);
    let mut review = PendingTxReview {
        tx_id: 1,
        action_key: "turn-38-action-1".into(),
        instance_id: "elsewhere".into(),
        account_id: None,
        outcome: PendingTxResolution::ConfirmedNotApplied,
        evidence: "reviewed".into(),
    };
    assert!(svc.resolve_pending_transaction(&review).is_err());
    review.instance_id.clone_from(&owner.instance_id);
    review.account_id = Some("foreign".into());
    assert!(svc.resolve_pending_transaction(&review).is_err());
    review.account_id = None;
    svc.resolve_pending_transaction(&review).unwrap();
    assert!(svc.snapshot().active_consumable.is_none());
}


#[test]
fn live_reroll_uses_profile_tp_ceiling_and_vetoes_carrot_debits() {
    use uma_vision::{ObservedFactorScreen, RerollCost, UniversalScreenHit};
    for carrots in [false, true] {
        let tmp = ScratchDir::new();
        let mut cfg = AppConfig::default();
        assert_eq!(cfg.factor_targets.max_tp_per_reroll, None);
        cfg.factor_targets.max_tp_per_reroll = Some(30);
        let (svc, dev) = hub_tests::session(cfg, &tmp);
        svc.set_frame_observer(Some(Arc::new(move |_, _, _, scene| {
            let mut c = ObservedControls::default();
            if scene == SceneId::FactorResult {
                let mut card = ObservedFactorScreen {
                    blue_stat: Some(1),
                    blue_stars: 2,
                    red_tag: Some("mile".into()),
                    red_stars: 2,
                    green_stars: 2,
                    confirm_tap: Some((7, 7)),
                    reroll_tap: Some((9, 9)),
                    reroll_remaining: Some(1),
                    reroll_tp: (!carrots).then_some(30),
                    reroll_carrots: carrots.then_some(30),
                    ..Default::default()
                };
                card.viewport.at_top = Some(true);
                card.viewport.at_bottom = Some(true);
                c.factor_screen = Some(card);
            } else {
                c.factor_modal = Some(UniversalScreenHit::FactorConfirmReroll {
                    tap: (15, 16),
                    cancel: (4, 16),
                    cost: if carrots { RerollCost::NotTp } else { RerollCost::Tp(30) },
                    tag: 3,
                });
            }
            c
        })));
        let bridge = svc.runtime_bridge();
        for (id, scene) in [(1, SceneId::FactorResult), (2, SceneId::FactorConfirm)] {
            bridge.step_observation_with_hint(
                &frame(id),
                &mapper(),
                true,
                None,
                id * 100,
                Some((scene, None)),
            );
        }
        let snap = svc.snapshot();
        assert_eq!(
            snap.active_consumable.is_some(),
            !carrots,
            "{:?}",
            snap.latest_flow_intent
        );
        let points = dev.tap_points.lock().unwrap();
        if carrots {
            // Such an offer is no offer, and its question is left.
            assert_eq!(points.as_slice(), [(7, 7), (4, 16)]);
        } else {
            assert_eq!(points.as_slice(), [(9, 9), (15, 16)]);
        }
    }
}

#[test]
fn cn_home_session_daily_spend_persists_across_restarts() {
    use crate::runtime_parity::daily_persistence::DailyStore;
    use crate::runtime_parity::state::daily_store_owner;
    let tmp = ScratchDir::new();
    let region = uma_core::ServerRegion::Cn;
    let k1 = daily_store_owner(region, "session:boot-a:mumu-2:1");
    let k2 = daily_store_owner(region, "session:boot-b:mumu-2:99");
    let other = daily_store_owner(region, "session:boot-b:mumu-3:99");
    assert_eq!(k1, k2);
    assert_ne!(k1, other);

    let mut store1 = DailyStore::open(&tmp.0, &k1, 10_000).unwrap();
    store1
        .commit(|s| {
            s.usage.rp_spent = 5;
            s.usage.shop_spent = 150;
            Ok(())
        })
        .unwrap();

    // Fresh launch with a different boot nonce and epoch on the same server day inherits spend caps.
    let store2 = DailyStore::open(&tmp.0, &k2, 20_000).unwrap();
    assert_eq!(store2.state().usage.rp_spent, 5);
    assert_eq!(store2.state().usage.shop_spent, 150);
    let store_other = DailyStore::open(&tmp.0, &other, 20_000).unwrap();
    assert_eq!(store_other.state().usage.rp_spent, 0);
}
