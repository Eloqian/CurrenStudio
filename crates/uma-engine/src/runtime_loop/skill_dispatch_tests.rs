//! Exercise the CN shop from pixels and cached OCR through the executor and ledger.
use super::*;
use crate::vision_skill_shop::cn_shop_tests::{label, raw_page};
use uma_brain::{CatalogSkill, GameCatalog};
use uma_vision::OcrTextBox;

const NAME: &str = "王牌较量";

#[test]
#[ignore = "requires private CURREN_REPLAY_DIR and CURREN_DATA_DIR"]
fn cn_evolution_replays_short_reveal_and_final_prompt_once() {
    let data = PathBuf::from(std::env::var_os("CURREN_DATA_DIR").unwrap());
    let dir = PathBuf::from(std::env::var_os("CURREN_REPLAY_DIR").unwrap());
    let tmp = ScratchDir::new();
    let mut cfg = AppConfig { ..Default::default() };
    cfg.prep.stop_before_factors = true;
    let (svc, dev) = hub_tests::session(cfg, &tmp);
    svc.load_and_attach_skill_models(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/models")).unwrap();
    svc.attach_runtime_resources(crate::RuntimeResourcePaths {
        ort_dll: Some(data.join("sidecars/onnxruntime.dll")),
        ocr_models: Some(data.join("ocr")),
    });
    svc.load_game_data(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/game_data")).unwrap();
    let refs = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    svc.load_vision_references_from_dir(&refs).unwrap();
    let observer = crate::DefaultFrameObserver::load_layouts_from_dir(&refs).unwrap().attach(&svc);
    svc.set_frame_observer(Some(observer));
    let step = |id, file, stable| {
        let mut f = uma_device::load_frame_png(&dir.join(format!("{file}.png"))).unwrap();
        f.frame_id = id;
        f.captured_at_ms = id * 1_000;
        let m = ViewportMapper::from_size(f.width, f.height).unwrap();
        svc.step_observed_frame(&f, &m, stable, f.captured_at_ms);
        svc.snapshot()
    };
    step(1, "t67-r19-result", true);
    step(2, "t67-evo-checked-2", true);
    let modal = step(3, "evo-20-actual", true);
    let tx = modal.active_consumable.as_ref().unwrap_or_else(|| panic!("{:?}", modal.latest_flow_intent));
    assert_eq!(tx.action_key, "evolve-100201111,100201211");
    let sent = dev.taps.load(Ordering::Relaxed);
    for i in [4, 5] {
        let first = step(i, "evo-live21/00085", false);
        assert_eq!(first.active_consumable.unwrap().tx_id, tx.tx_id);
        assert_eq!(dev.taps.load(Ordering::Relaxed), sent);
    }
    let last = step(6, "evo-21-live", true);
    assert!(last.active_consumable.is_none(), "{:?}", last.latest_flow_intent);
    assert_eq!(dev.taps.load(Ordering::Relaxed), sent + 1);
    let grade = step(7, "evo-21-last", true);
    assert!(grade.active_consumable.is_none());
    assert_eq!(dev.taps.load(Ordering::Relaxed), sent + 2, "{:?}", grade.latest_flow_intent);
    let result = step(8, "t67-final-stop-factors", true);
    assert!(matches!(result.run_status, SessionRunStatus::Paused { ref reason, .. }
        if reason == "stop before factors"), "{:?}", result.latest_flow_intent);
    assert_eq!(dev.taps.load(Ordering::Relaxed), sent + 2);
}

fn panel(tag: u16) -> (Frame, Vec<OcrTextBox>) {
    let mut pixels = vec![240; 720 * 1280 * 4];
    let mut button = |x: usize, y: usize, w: usize, h: usize, color: [u8; 4]| {
        for row in y..y + h {
            for col in x..x + w {
                let i = (row * 720 + col) * 4;
                let ink = (row.abs_diff(y + h / 2) < 8) && (col.abs_diff(x + w / 2) < 33);
                pixels[i..i + 4].copy_from_slice(if ink { &[30, 30, 30, 255] } else { &color });
            }
        }
    };
    let labels = match tag {
        0xF690 => {
            button(90, 1030, 238, 50, [20, 188, 237, 255]);
            button(432, 1050, 200, 62, [245, 85, 151, 255]);
            vec![
                label("技能", 175, 1045, 70),
                // Real pages read both with and without the mark.
                label("养成结束！", 475, 1070, 120),
            ]
        }
        0xF692 => {
            button(54, 1140, 293, 82, [250; 4]);
            button(374, 1140, 293, 82, [100, 220, 30, 255]);
            vec![
                label("技能获取确认", 240, 80, 220),
                label("是否获得以下技能？", 200, 190, 320),
                label("技能点数", 100, 240, 125),
                label("500→140", 330, 240, 230),
                label(NAME, 170, 390, 210),
                label("取消", 155, 1170, 85),
                label("技能获取", 450, 1170, 130),
            ]
        }
        0xF693 => {
            button(54, 795, 293, 82, [250; 4]);
            button(374, 795, 293, 82, [100, 220, 30, 255]);
            vec![
                label("即将放弃获得技能回到首页", 160, 600, 400),
                label("取消", 155, 824, 85),
                label("确定", 477, 824, 85),
            ]
        }
        // The dialog that ends the career while 指定因子通行证 is active, places as recorded.
        0xF694 => vec![
            label("养成结束确认", 266, 314, 188),
            label("0", 300, 634, 24),
            label("指定因子后结束", 89, 770, 207),
            label("指定因子通行证生效中", 101, 801, 182),
            label("完成", 498, 769, 62),
            label("还剩29天截止", 133, 828, 120),
            label("取消", 320, 902, 80),
        ],
        // What follows its left card, before and after the choice.
        0xF695 | 0xF696 => {
            button(54, 860, 293, 82, [250; 4]);
            if tag == 0xF696 { button(374, 860, 293, 82, [100, 220, 30, 255]); }
            vec![
                label("确认指定因子", 260, 345, 200),
                label("指定因子通行证生效中", 250, 495, 220),
                label("必定获得所指定的因子", 220, 588, 280),
                label(if tag == 0xF696 { "力量" } else { "未选择因子" }, 110, 662, 60),
                label(if tag == 0xF696 { "变更" } else { "选择" }, 588, 666, 52),
                label("取消", 155, 888, 85),
                label("指定后结束", 447, 888, 150),
            ]
        }
        0xF697 | 0xF698 => {
            button(54, 1150, 293, 82, [250; 4]);
            if tag == 0xF698 {
                button(52, 316, 34, 34, [100, 220, 30, 255]);
                button(374, 1150, 293, 82, [100, 220, 30, 255]);
            }
            vec![
                label("请选择1个想指定的因子", 200, 105, 320),
                label("速度", 109, 222, 70),
                label("耐力", 398, 220, 70),
                label("力量", 108, 318, 73),
                label("毅力", 400, 320, 68),
                label("取消", 155, 1178, 85),
                label("确定", 477, 1178, 85),
            ]
        }
        _ => unreachable!(),
    };
    (
        Frame {
            width: 720,
            height: 1280,
            format: PixelFormat::Rgba8,
            frame_id: 0,
            captured_at_ms: 0,
            bytes: pixels.into(),
        },
        labels,
    )
}

#[test]
fn cn_staged_debit_checkout_and_abandon_completion_reach_device() {
    let tmp = ScratchDir::new();
    let mut cfg = AppConfig {
        ..Default::default()
    };
    cfg.skill_prefs.must_buy_skill_ids = vec![201901];
    cfg.factor_targets.order = vec!["power".into()];
    let (svc, dev) = hub_tests::session(cfg, &tmp);
    svc.load_and_attach_skill_models(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/models")).unwrap();
    let skill = CatalogSkill {
        id: 201901,
        name: NAME.into(),
        group_id: 20190,
        rarity: 2,
        rate: 2,
        grade: 508,
        cost: 180,
        display_order: 201901,
        category: 0,
    };
    svc.attach_catalog(Arc::new(GameCatalog::from_parts(
        vec![],
        vec![skill])));
    let refs = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    svc.load_vision_references_from_dir(&refs).unwrap();
    let observer = crate::DefaultFrameObserver::load_layouts_from_dir(&refs)
        .unwrap()
        .attach(&svc);
    svc.set_frame_observer(Some(observer.clone()));
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let mut id = 0;
    let mut step = |(mut frame, boxes): (Frame, Vec<OcrTextBox>), tag, expected: &str, taps| {
        id += 1;
        frame.frame_id = id;
        frame.captured_at_ms = id * 1_000;
        assert_eq!(
            uma_vision::structural_screen::classify_career_screen_ocr(&frame, &mapper, &boxes),
            (tag < 0xF695).then_some((SceneId::SkillPurchase, tag))
        );
        svc.runtime.lock().unwrap().cached_ocr_frame = Some((frame.clone(), Arc::new(boxes)));
        let controls = observer(&frame, &mapper, true, SceneId::SkillPurchase);
        if tag == 0xF693 {
            assert!(controls.career_completion.is_some());
            assert_eq!(controls.career_completion, controls.continue_button);
        }
        if tag == 0xF691
            && let Some(shop) = &controls.skill_shop
            && shop.confirm_tap.is_some()
        {
            assert_eq!(
                shop.cards[0].cart_state(),
                uma_vision::skill_scan::SkillCartState::Staged
            );
        }
        svc.step_observed_frame(&frame, &mapper, true, frame.captured_at_ms);
        let snap = svc.snapshot();
        let intent = snap.latest_flow_intent.as_ref().unwrap();
        let reason = match intent {
            ActionIntent::Tap { reason, .. }
            | ActionIntent::ConsumableTap { reason, .. }
            | ActionIntent::Wait { reason, .. } => reason,
            _ => panic!("frame {id}: {intent:?}"),
        };
        assert_eq!(reason, expected, "frame {id}: {intent:?}");
        assert_eq!(
            dev.taps.load(Ordering::Relaxed),
            taps,
            "frame {id}: {intent:?}"
        );
        assert_eq!(
            snap.active_consumable.as_ref().map(|tx| tx.kind),
            (tag == 0xF692).then_some(uma_core::ConsumableKind::PurchaseSkill)
        );
    };
    step(panel(0xF690), 0xF690, "open post-run skill purchase", 1);
    step(
        raw_page(500, true, false, NAME),
        0xF691,
        "stage skill: 王牌较量",
        2,
    );
    step(
        raw_page(500, false, true, NAME),
        0xF691,
        "await skill stage confirmation",
        2,
    );
    step(
        raw_page(140, false, true, NAME),
        0xF691,
        "confirm vision skill purchase",
        3,
    );
    step(panel(0xF692), 0xF692, "confirm vision skill modal", 4);
    let (frame, mut acquired) = raw_page(140, false, false, NAME);
    acquired.iter_mut().find(|b| b.text == "360").unwrap().text = "已获得".into();
    step((frame, acquired), 0xF691, "finish vision skill shop", 5);
    step(panel(0xF690), 0xF690, "finish post-run skill hub", 6);
    step(panel(0xF694), 0xF694, "fix a factor with the pass", 7);
    step(panel(0xF695), 0xF695, "choose the factor to fix", 8);
    step(panel(0xF697), 0xF697, "select the factor to fix", 9);
    step(panel(0xF698), 0xF698, "confirm the factor to fix", 10);
    step(panel(0xF696), 0xF696, "end the career with the fixed factor", 11);
    // Not a page of this order, but it ends the career without one.
    step(panel(0xF693), 0xF693, "confirm career completion", 12);
    let points = dev.tap_points.lock().unwrap();
    assert!((625..674).contains(&points[1].0) && (720..780).contains(&points[1].1));
    assert!((374..667).contains(&points[11].0) && (795..877).contains(&points[11].1));
}
