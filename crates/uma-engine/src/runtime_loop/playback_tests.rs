use super::*;
use uma_vision::SkipSpeedState;
use uma_vision::chrome::{CareerBarChrome, ChromeFacts, ModalHeaderHit, ModalHeaderKind};

fn playing() -> (ScratchDir, EngineService, Arc<CountingDevice>) {
    let tmp = ScratchDir::new();
    let svc = EngineService::new(AppConfig { ..Default::default() });
    let dev = Arc::new(CountingDevice::default());
    svc.attach_device(dev.clone(), &tmp.0.join("ledger.jsonl")).unwrap();
    svc.set_input_lease(InputLease::Auto);
    svc.try_set_run_status(SessionRunStatus::Running).unwrap();
    (tmp, svc, dev)
}

#[test]
fn cold_cutscene_dispatch_has_real_authority_then_first_lobby_seeds_larc() {
    let (_tmp, svc, dev) = playing();
    let hook = svc.settled_hook_with_hint();
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| panic!("unexpected playback OCR"))));
    let chrome = Some(ChromeFacts { cutscene_skip: Some((20, 21)), ..Default::default() });
    for (id, settled) in [(1, true), (2, false)] {
        let stability = FrameStability { chrome, settled, animation_probe: !settled };
        hook(&frame(id), &mapper(), stability, Some((SceneId::Unknown, None)), svc.handoff_generation());
        assert_eq!(dev.taps.load(Ordering::Relaxed), (id - 1) as usize);
    }
    let game = svc.snapshot().game.unwrap();
    assert_eq!(game.scene, SceneId::CareerPlayback);
    assert!(game.valid_turn().is_none());
    assert!(!svc.capture_state.read().unwrap().last_frame_stable);
    assert_eq!(*dev.tap_points.lock().unwrap(), [(20, 21)]);
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| ObservedControls {
        hud_turn: Some(uma_vision::VisionTurnObservation { turn: Some(1), ..Default::default() }),
        ..Default::default()
    })));
    hook(&frame(3), &mapper(), SETTLED, Some((SceneId::CultivationLobby, None)), svc.handoff_generation());
    let lobby = svc.snapshot().game.unwrap();
    assert_eq!(lobby.identity.run_id, game.identity.run_id);
    assert_eq!(lobby.valid_turn(), Some(1));
    let rt = svc.runtime.lock().unwrap();
    let tracker = &rt.vision_tracker;
    assert!(tracker.started_from_turn1);
    assert_eq!(tracker.bundle.as_ref().unwrap().turn, 1);
}

#[test]
fn turnless_playback_and_modal_seed_only_an_opening_lobby() {
    for turn in [1, 20] {
        let (_tmp, svc, _dev) = playing();
        svc.set_frame_observer(Some(Arc::new(move |_, _, _, scene| ObservedControls {
            hud_turn: (scene == SceneId::CultivationLobby).then_some(uma_vision::VisionTurnObservation {
                turn: Some(turn), ..Default::default()
            }),
            ..Default::default()
        })));
        let hook = svc.settled_hook_with_hint();
        for (id, scene) in [(1, SceneId::CareerPlayback), (2, SceneId::SystemModal), (3, SceneId::CultivationLobby)] {
            hook(&frame(id), &mapper(), SETTLED, Some((scene, None)), svc.handoff_generation());
            assert_eq!(svc.snapshot().game.unwrap().scene, scene);
        }
        let rt = svc.runtime.lock().unwrap();
        let tracker = &rt.vision_tracker;
        assert_eq!(tracker.started_from_turn1, turn == 1);
    }
}

fn dialogue() -> ChromeFacts {
    ChromeFacts {
        career_bar: Some(CareerBarChrome {
            active_log_menu: true,
            skip: Some(SkipSpeedState::TwoX),
            skip_tap: Some((7, 21)),
            ..Default::default()
        }),
        dialogue_bubble: Some((12, 18)),
        ..Default::default()
    }
}

#[test]
fn each_inheritance_page_advances_once_without_enabling_the_dimmed_bar() {
    let (_tmp, svc, dev) = playing();
    let bridge = svc.runtime_bridge();
    let mut facts = dialogue();
    facts.career_bar = Some(CareerBarChrome { skip: Some(SkipSpeedState::Off), ..Default::default() });
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| ObservedControls::default())));
    for id in 1..=13 {
        let mut f = frame(id);
        f.captured_at_ms = id * 500;
        let m = mapper();
        if id >= 3 {
            let line = |text: &str, corners| uma_vision::OcrTextBox {
                rect_px: uma_vision::AnchoredRegion { corners, zone: uma_core::AnchorZone::Scale }
                    .pixels(&m).unwrap(),
                text: text.into(),
                confidence: 1.0,
            };
            let first = if id == 3 { "删除" } else { "继承完毕！" };
            // The bubble scrolls: the first line is gone from the third page.
            let page: &[&str] = match id {
                ..8 => &[first],
                8..10 => &[first, "速度的上限提升了9"],
                _ => &["速度的上限提升了9", "速度提升了12", "耐力的上限提升了32"],
            };
            let lines: Vec<_> = page.iter().enumerate().map(|(i, text)| {
                let y = 0.767 + 0.03 * i as f64;
                line(text, [0.10, y, 0.44, y + 0.024])
            }).collect();
            svc.runtime.lock().unwrap().cached_ocr_frame = Some((f.clone(), Arc::new(lines)));
        }
        let origin = crate::runtime_loop::FrameOrigin {
            scene_hint: Some((SceneId::Unknown, None)),
            capture_generation: Some(svc.handoff_generation()),
            animation_probe: false,
            chrome: Some(facts),
        };
        bridge.step_observation(&f, &m, true, None, f.captured_at_ms, origin);
        assert_eq!(dev.taps.load(Ordering::Relaxed), [5, 9, 11].iter().filter(|&&at| id >= at).count(), "frame {id}");
    }
    assert_eq!(*dev.tap_points.lock().unwrap(), [(12, 18); 3]);
    assert_eq!(svc.snapshot().game.unwrap().scene, SceneId::CareerPlayback);
}

#[test]
fn unclassified_manual_text_never_advances_a_retained_dialogue() {
    let (_tmp, svc, dev) = playing();
    let hook = svc.settled_hook_with_hint();
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| {
        count.fetch_add(1, Ordering::Relaxed);
        ObservedControls::default()
    })));
    for id in 1..=2 {
        let f = frame(id);
        let labels = vec![uma_vision::OcrTextBox {
            text: "删除".into(),
            confidence: 1.,
            rect_px: uma_core::StageRect { x: 4, y: 8, width: 8, height: 3 },
        }];
        assert!(uma_vision::structural_screen::classify_modal_ocr(&f, &mapper(), &labels).is_none());
        assert!(uma_vision::structural_screen::has_protected_modal_text(&labels));
        svc.runtime.lock().unwrap().cached_ocr_frame = Some((f.clone(), Arc::new(labels)));
        let probe = FrameStability { chrome: Some(dialogue()), ..SETTLED };
        hook(&f, &mapper(), probe, Some((SceneId::Unknown, None)), svc.handoff_generation());
    }
    let mut covered = dialogue();
    covered.modal_header =
        Some(ModalHeaderHit { kind: ModalHeaderKind::UmaGreen, top_norm: 0.20, bottom_norm: 0.26 });
    for (id, scene, facts) in [
        (3, SceneId::Unknown, covered),
        (4, SceneId::Training, dialogue()),
        (5, SceneId::Unknown, ChromeFacts::default()),
    ] {
        let probe = FrameStability { chrome: Some(facts), ..SETTLED };
        hook(&frame(id), &mapper(), probe, Some((scene, None)), svc.handoff_generation());
    }
    assert_eq!(calls.load(Ordering::Relaxed), 5);
    assert_eq!(dev.taps.load(Ordering::Relaxed), 0);
}

#[test]
fn settled_race_chevrons_use_only_the_playback_route() {
    let (_tmp, svc, dev) = playing();
    svc.set_frame_observer(Some(Arc::new(|_, _, _, scene| {
        assert_eq!(scene, SceneId::CareerPlayback);
        ObservedControls { continue_button: Some((17, 19)), ..Default::default() }
    })));
    let hook = svc.settled_hook_with_hint();
    for (id, tag) in [(1, None), (2, Some(0xF502))] {
        hook(&frame(id), &mapper(), SETTLED, Some((SceneId::CareerPlayback, tag)), svc.handoff_generation());
        assert_eq!(dev.taps.load(Ordering::Relaxed), (id - 1) as usize);
    }
    assert_eq!(svc.snapshot().game.unwrap().scene, SceneId::CareerPlayback);
    assert_eq!(*dev.tap_points.lock().unwrap(), [(17, 19)]);
}

#[test]
fn skip_preempts_known_event_and_unchanged_pill_waits_for_readback() {
    let (_tmp, svc, dev) = playing();
    let hook = svc.settled_hook_with_hint();
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| panic!("unexpected toggle OCR"))));
    let mut chrome = dialogue();
    chrome.career_bar.as_mut().unwrap().skip = Some(SkipSpeedState::Off);
    for id in 1..=3 {
        let probe = FrameStability { chrome: Some(chrome), ..SETTLED };
        hook(&frame(id), &mapper(), probe, Some((SceneId::EventChoice, None)), svc.handoff_generation());
    }
    assert_eq!(*dev.tap_points.lock().unwrap(), [(7, 21)]);
}

#[test]
fn intervening_animation_without_the_bar_breaks_debounce() {
    let (_tmp, svc, dev) = playing();
    let hook = svc.settled_hook_with_hint();
    for id in 1..=4 {
        let chrome = if id == 2 {
            ChromeFacts::default()
        } else {
            ChromeFacts { cutscene_skip: Some((20, 21)), ..Default::default() }
        };
        let probe = FrameStability { chrome: Some(chrome), ..PROBE };
        hook(&frame(id), &mapper(), probe, Some((SceneId::Unknown, None)), svc.handoff_generation());
        assert_eq!(dev.taps.load(Ordering::Relaxed), usize::from(id == 4));
    }
}

#[test]
fn dialogue_requires_a_settled_read_and_a_new_page_before_another_tap() {
    let (_tmp, svc, dev) = playing();
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| ObservedControls::default())));
    let bridge = svc.runtime_bridge();
    let m = mapper();
    let rect_px = uma_vision::AnchoredRegion {
        corners: [0.10, 0.76, 0.60, 0.84], zone: uma_core::AnchorZone::Scale,
    }.pixels(&m).unwrap();
    for id in 1..=15 {
        let mut f = frame(id);
        f.captured_at_ms = id * 500;
        let stable = if id == 3 || id == 4 { PROBE } else { SETTLED };
        if id > 2 {
            let text = match id {
                1..=6 => "加油！",
                7..=10 => "加油……",
                11..=12 => "消耗训练值",
                _ => "到了比赛的日子",
            };
            let boxes = vec![uma_vision::OcrTextBox { rect_px, text: text.into(), confidence: 0.99 }];
            svc.runtime.lock().unwrap().cached_ocr_frame = Some((f.clone(), Arc::new(boxes)));
        }
        let origin = crate::runtime_loop::FrameOrigin {
            scene_hint: Some((SceneId::Unknown, None)),
            capture_generation: Some(svc.handoff_generation()),
            animation_probe: stable.animation_probe,
            chrome: Some(dialogue()),
        };
        bridge.step_observation(&f, &m, stable.settled, None, f.captured_at_ms, origin);
        let expected = usize::from(id >= 6) + usize::from(id >= 14);
        assert_eq!(dev.taps.load(Ordering::Relaxed), expected, "frame {id}");
    }
}
