use super::*;

#[test]
fn formation_summary_has_priority_over_background_and_conflicting_trainee_text() {
    use crate::vision_prep::tests::{b, mk};
    use uma_vision::{AnchoredRegion, CardSignature, CardSignatureIndex};
    let (w, h) = (720, 1280);
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let frame = mk(w, h, &[
        ([0.02, 0.025, 0.98, 0.073], [140, 210, 32, 255]),
        ([0.09, 0.14, 0.15, 0.19], [210, 80, 40, 255]),
    ]);
    let portrait = AnchoredRegion {
        corners: [0.0837, 0.1317, 0.1959, 0.1948], zone: uma_core::AnchorZone::Scale,
    };
    let vector = CardSignature::from_region(&frame, &mapper, portrait).unwrap();
    let index = CardSignatureIndex {
        side: uma_vision::CARD_SIG_SIDE,
        entries: vec![CardSignature { id: 100201, vector }],
        ..Default::default()
    };
    let mut cat = uma_brain::GameCatalog::default();
    let card = |id, title: &str| uma_brain::CatalogCard {
        id, name: title.into(), character_id: 1002, nickname: "铃鹿".into(),
        character_name: Some("无声铃鹿".into()), card_type: None, rarity: None,
    };
    let mut other = card(100101, "[特别梦想家]");
    other.character_id = 1001;
    other.character_name = Some("特别周".into());
    other.nickname = "特别周".into();
    cat.set_trainee_cards_for_test(vec![card(100201, "[无声无瑕]"), card(100202, "[浪间翠玉]"), other]);
    let svc = EngineService::new(AppConfig::default());
    svc.runtime.lock().unwrap().catalog = Some(Arc::new(cat));
    let observe = crate::DefaultFrameObserver {
        trainee_index: Some(index), ..Default::default()
    }.attach(&svc);
    for (title, name, expected) in [
        ("[无声无瑕]", "无声铃鹿", Some(100201)), ("", "", Some(100201)),
        ("[浪间翠玉]", "无声铃鹿", None), ("", "特别周", None),
    ] {
        let labels = vec![
            b("编成信息", [0.41, 0.04, 0.59, 0.06], w, h),
            b("养成优俊少女", [0.05, 0.10, 0.20, 0.12], w, h),
            b("协助卡", [0.05, 0.47, 0.13, 0.49], w, h),
            b("关闭", [0.45, 0.91, 0.55, 0.94], w, h),
            b(title, [0.26, 0.15, 0.41, 0.17], w, h),
            b(name, [0.26, 0.18, 0.41, 0.20], w, h),
            b("[浪间翠玉]", [0.26, 0.33, 0.41, 0.36], w, h),
        ];
        let mut rt = svc.runtime.lock().unwrap();
        rt.cached_ocr_frame = Some((frame.clone(), Arc::new(labels)));
        let scene = rt.recognize_settled_scene_with_hint(
            &frame, &mapper, (SceneId::Training, None), &uma_vision::chrome::probe_chrome(&frame, &mapper),
        );
        drop(rt);
        assert_eq!(scene, (SceneId::SystemModal, Some(0xF6F2)));
        let c = observe(&frame, &mapper, true, scene.0);
        assert!(c.formation_summary && c.deck_slots.is_some() && c.trainee_status.is_none());
        assert!(c.continue_button.is_none() && c.dismiss_notice.is_some());
        assert_eq!(c.observed_uma_id, expected);
    }
}
