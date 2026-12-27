use super::*;
use uma_core::{AnchorZone, PixelFormat, StageRect};
use uma_vision::{AnchoredRegion, OcrTextBox};

fn label(text: &str, x: u32, y: u32) -> OcrTextBox {
    OcrTextBox {
        text: text.into(),
        confidence: 0.99,
        rect_px: StageRect {
            x: x - 14,
            y: y - 5,
            width: 28,
            height: 10,
        },
    }
}

fn fixture() -> (Frame, ViewportMapper) {
    let mut bytes = [48, 48, 48, 255].repeat(180 * 320);
    for (i, p) in bytes
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .take(180 * 34)
        .enumerate()
    {
        p[1] = ((i * 37 + i / 180) % 251) as u8;
    }
    for y in 227..300 {
        for x in 50..155 {
            let i = 4 * (180 * y + x);
            bytes[i..i + 4].copy_from_slice(&[100, 220, 30, 255]);
        }
    }
    (
        Frame {
            frame_id: 1,
            captured_at_ms: 0,
            width: 180,
            height: 320,
            format: PixelFormat::Rgba8,
            bytes: bytes.into(),
        },
        ViewportMapper::from_size(180, 320).unwrap(),
    )
}

fn register(rt: &mut RuntimeController, scene: SceneId, f: &Frame, m: &ViewportMapper) {
    let region = AnchoredRegion {
        corners: [0., 0., 1., 0.10],
        zone: AnchorZone::Top,
    };
    rt.scene_recognizer
        .add_reference(scene, region, f, m)
        .unwrap();
}

#[test]
fn legacy_title_wins_ten_frames_against_a_perfect_trainee_template() {
    let (mut frame, mapper) = fixture();
    let svc = crate::EngineService::new(AppConfig::default());
    register(
        &mut svc.runtime.lock().unwrap(),
        SceneId::PrepTrainee,
        &frame,
        &mapper,
    );
    let labels = Arc::new(vec![
        label("选择继承优俊少女", 90, 16),
        label("契合度", 90, 120),
    ]);
    for id in 1..=10 {
        frame.frame_id = id;
        {
            let mut rt = svc.runtime.lock().unwrap();
            assert_eq!(
                rt.scene_recognizer.recognize(&frame, &mapper),
                SceneId::PrepTrainee
            );
            rt.cached_ocr_frame = Some((frame.clone(), labels.clone()));
        }
        svc.step_settled_observation(&frame, &mapper, true, &Default::default(), None, id * 100);
        assert_eq!(
            svc.capture_state.read().unwrap().last_scene,
            SceneId::PrepLegacy
        );
        assert_eq!(
            svc.committer.read().unwrap().latest().unwrap().scene,
            SceneId::PrepLegacy
        );
    }
    let mut rt = svc.runtime.lock().unwrap();
    for scene in [SceneId::Unknown, SceneId::SystemModal, SceneId::PrepTrainee] {
        let hint = (scene, Some(0));
        assert_eq!(
            rt.recognize_settled_scene_with_hint(&frame, &mapper, hint, &Default::default()),
            (SceneId::PrepLegacy, None)
        );
    }
}

#[test]
fn foreground_controls_win_over_the_background_template() {
    use SceneId::*;
    use uma_vision::universal_modal::REWARD_ADVANCE_TAG;
    let (f, m) = fixture();
    for background in [PrepTrainee, RaceResult] {
        let mut rt = RuntimeController::from_config(&AppConfig::default());
        register(&mut rt, background, &f, &m);
        for (title, button, item, scene, tag) in [
            ("训练值不足", "回复", None, StaminaRecovery, 0xF401),
            ("完成养成", "前往主页", None, RaceResult, 0xF001),
            ("获得报酬", "下一页", None, RaceResult, 0xF00E),
            (
                "获得报酬",
                "下一页",
                Some("萝卜×10"),
                RaceResult,
                0xF000 + REWARD_ADVANCE_TAG,
            ),
            (
                "解锁角色剧情",
                "下一页",
                Some("马尼×100"),
                RaceResult,
                0xF000 + REWARD_ADVANCE_TAG,
            ),
            (
                "殿堂优俊少女人数已达上限",
                "前往移籍",
                None,
                VeteranRoster,
                0xF710,
            ),
            (
                "名人堂优俊少女已达上限",
                "前往",
                Some("开始养成需要先转队名人堂优俊少女"),
                VeteranRoster,
                0xF710,
            ),
        ] {
            let mut boxes = vec![
                label(title, 90, if scene == VeteranRoster { 120 } else { 20 }),
                label(button, 125, 242),
            ];
            if let Some(text) = item {
                boxes.push(label(text, 90, 110));
            }
            rt.cached_ocr_frame = Some((f.clone(), Arc::new(boxes)));
            assert_eq!(
                rt.recognize_settled_scene(&f, &m),
                (scene, Some(tag)),
                "{title}"
            );
        }
    }
}

#[test]
fn a_goal_race_notice_is_seen_over_the_lobby_behind_it() {
    let (mut f, m) = fixture();
    let mut bytes = f.bytes.to_vec();
    for y in 227..300 {
        for x in 10..48 {
            bytes[4 * (180 * y + x)..][..3].copy_from_slice(&[250, 250, 250]);
        }
    }
    f.bytes = bytes.into();
    let mut rt = RuntimeController::from_config(&AppConfig::default());
    register(&mut rt, SceneId::CultivationLobby, &f, &m);
    for title in ["无法参加目标赛事", "目标达成次数不足"] {
        let boxes = vec![label(title, 90, 80), label("取消", 30, 242), label("前往赛事", 125, 242)];
        rt.cached_ocr_frame = Some((f.clone(), Arc::new(boxes)));
        let tag = 0xF300 + uma_vision::universal_modal::GOAL_RACE_TAG;
        assert_eq!(rt.recognize_settled_scene(&f, &m), (SceneId::SystemModal, Some(tag)), "{title}");
    }
}

#[test]
fn login_does_not_treat_a_skip_colored_patch_as_a_race() {
    let (w, h) = (720, 1280);
    let mut pixels = vec![0; w * h * 4];
    for ([x0, y0, x1, y1], color) in [
        ([630, 1203, 673, 1239], [136, 75, 29, 255]),
        ([642, 1210, 662, 1233], [250, 250, 250, 255]),
    ] {
        for y in y0..y1 {
            for x in x0..x1 {
                let i = 4 * (y * w + x);
                pixels[i..i + 4].copy_from_slice(&color);
            }
        }
    }
    let f = Frame {
        frame_id: 1,
        captured_at_ms: 1,
        width: w as u32,
        height: h as u32,
        format: PixelFormat::Rgba8,
        bytes: pixels.into(),
    };
    let m = ViewportMapper::from_size(f.width, f.height).unwrap();
    assert!(uma_vision::probe_in_race_skip_button(&f, &m, &[]).is_some());
    let mut rt = RuntimeController::from_config(&AppConfig::default());
    rt.cached_ocr_frame = Some((f.clone(), Arc::default()));
    for scene in [SceneId::TitleStart, SceneId::Home, SceneId::PrepConfirm, SceneId::RaceEntry] {
        rt.recovery.observe_frame(&f, scene, false, 0);
        let expected = if scene == SceneId::RaceEntry {
            (SceneId::CareerPlayback, Some(0xF502))
        } else {
            (SceneId::Unknown, None)
        };
        assert_eq!(rt.recognize_settled_scene(&f, &m), expected);
    }
    // Stale career last_known_scene after freeze reset / relaunch must never pass login guard.
    rt.last_known_scene = Some(SceneId::Training);
    assert_eq!(rt.recovery.take_relaunch_allowed(50_000), Ok(true));
    assert_eq!(rt.recognize_settled_scene(&f, &m).0, SceneId::Unknown);
}

#[test]
fn day_change_is_a_notice_with_or_without_a_daily_suite() {
    let (frame, mapper) = fixture();
    let labels = Arc::new(vec![
        label("日期变化", 90, 100),
        label("日期发生了变化", 90, 160),
        label("确定", 90, 240),
    ]);
    for daily in [false, true] {
        let svc = crate::EngineService::new(AppConfig::default());
        if daily {
            svc.start_daily_suite(None).unwrap();
        }
        let mut rt = svc.runtime.lock().unwrap();
        assert_eq!(rt.daily.is_some(), daily);
        rt.cached_ocr_frame = Some((frame.clone(), labels.clone()));
        let (scene, _) = rt.recognize_settled_scene(&frame, &mapper);
        assert_eq!(scene, SceneId::SystemModal, "daily={daily}");
    }
}

#[test]
fn uaf_foreground_titles_override_background_scene_hints_with_their_own_anchors() {
    let (frame, mapper) = fixture();
    let mut rt = RuntimeController::from_config(&AppConfig::default());
    let mut layout = uma_vision::UafRoiLayout::default();
    let mut words = uma_vision::UafLexicon::default();
    layout.consultation_modal.confirmation.header_region = Some(AnchoredRegion {
        corners: [0.1, 0.25, 0.9, 0.35], zone: AnchorZone::Scale,
    });
    layout.concert_prompt.header_region = Some(AnchoredRegion {
        corners: [0.1, 0.6, 0.9, 0.7], zone: AnchorZone::Scale,
    });
    words.consultation_modal.confirm_title = vec!["商量竞技训练吗".into()];
    words.concert_prompt.title = vec!["确定要前往演出吗".into()];
    layout.tournament_result.header_region = Some(AnchoredRegion {
        corners: [0.1, 0.06, 0.9, 0.16], zone: AnchorZone::Scale,
    });
    words.tournament.result_title = vec!["大赛成绩".into()];
    rt.uaf_layout = Some(Arc::new(layout));
    rt.uaf_lexicon = Some(Arc::new(words));
    for (hint, question, y, target, tag) in [
        (SceneId::Training, "商量竞技训练吗", 95, SceneId::UafConsultation, uma_vision::UAF_SUBPAGE_CONSULT_CONFIRM),
        (SceneId::RaceResult, "确定要前往演出吗", 210, SceneId::SystemModal, uma_vision::UAF_SUBPAGE_CONCERT_PROMPT),
    ] {
        rt.cached_ocr_frame = Some((frame.clone(), Arc::new(vec![label(question, 90, y)])));
        let scene = rt.recognize_settled_scene_inner(&frame, &mapper, (hint, Some(30)), &Default::default());
        assert_eq!(scene, (target, Some(tag)));
    }
    let mut read = |background, boxes| {
        rt.cached_ocr_frame = Some((frame.clone(), Arc::new(boxes)));
        rt.recognize_settled_scene_inner(&frame, &mapper, (background, Some(30)), &Default::default())
    };
    for background in [SceneId::Training, SceneId::CultivationLobby] {
        for word in ["等级 12", "剩余 3", "剩余2次", "商量", "训练", "休息", "大赛"] {
            let typical = vec![label(word, 90, 36), label(word, 90, 95), label(word, 90, 210)];
            assert_eq!(read(background, typical), (background, Some(30)));
        }
        let result = vec![label("大赛成绩", 90, 36), label("继续", 110, 265)];
        assert_eq!(read(background, result), (SceneId::RaceResult, Some(uma_vision::UAF_SUBPAGE_TOURNAMENT_RESULT)));
        let interrupted = vec![label("商量竞技训练吗", 90, 95), label("连接错误", 90, 120), label("重试", 110, 265)];
        assert_eq!(read(background, interrupted).0, SceneId::ConnectionError);
    }
}
