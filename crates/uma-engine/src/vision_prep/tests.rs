use super::*;

mod carousel_tests {
    use super::carousel::{bind, focused};
    use super::*;
    use crate::StateCommitter;
    use crate::runtime_tests::{proposal, screen};
    use uma_core::{AppConfig, PixelFormat, SceneId, StageRect, StateSource};

    fn title(name: &str, x: u32) -> OcrTextBox {
        OcrTextBox {
            text: name.into(),
            confidence: 0.99,
            rect_px: StageRect {
                x: x - 30,
                y: 240,
                width: 60,
                height: 30,
            },
        }
    }

    #[test]
    fn adjacent_scenario_names_never_override_focus() {
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        for (focused_name, adjacent, expected) in [
            ("U.A.F", "URA", 6),
            ("URA", "UAF", 0),
        ] {
            let boxes = [title(adjacent, 520), title(focused_name, 360)];
            assert_eq!(focused(&mapper, &boxes), Some(expected));
        }
        assert_eq!(focused(&mapper, &[title("UAF", 250), title("URA", 470)]), None);
        assert_eq!(focused(&mapper, &[title("UAF", 680)]), None);
    }

    #[test]
    fn moving_toward_uaf_needs_a_visible_mapped_arrow() {
        let (w, h) = (960, 1280);
        let mut bytes = vec![0; (w * h * 4) as usize];
        for row in bytes.chunks_exact_mut((w * 4) as usize) {
            row[120 * 4..840 * 4].fill(250);
        }
        let mapper = ViewportMapper::detect_from_rgba(w, h, &bytes).unwrap();
        let cfg = AppConfig {
            ..Default::default()
        };
        let game = StateCommitter::new("t", StateSource::Vision)
            .commit(proposal("carousel"))
            .unwrap();
        let scr = screen(SceneId::PrepScenario);
        let controls = ObservedControls {
            continue_button: Some((480, 1080)),
            prep_ocr_boxes: vec![title("URA", 480)],
            ..Default::default()
        };
        for (color, expected) in [([150, 150, 150], None), ([100, 220, 30], Some((783, 448)))] {
            for y in 428u32..=468 {
                let tip = 796 - y.abs_diff(448);
                for x in tip - 10..=tip {
                    let pixel = ((y * w + x) * 4) as usize;
                    bytes[pixel..pixel + 3].copy_from_slice(&color);
                }
            }
            let frame = Frame {
                frame_id: 1,
                width: w,
                height: h,
                format: PixelFormat::Rgba8,
                captured_at_ms: 0,
                bytes: bytes.clone().into(),
            };
            let mut ctx = ScenarioContext::new(&game, &scr, &cfg, 0);
            bind(&mut ctx, &frame, &mapper, &controls);
            assert_eq!(ctx.prep.scenario_button, None);
            assert_eq!(ctx.prep.scenario_arrow, expected);
        }
    }
}

mod drink {
    use super::stamina::bind_stamina;
    use super::*;
    use crate::StateCommitter;
    use crate::runtime_tests::{proposal, screen};
    use crate::scenarios::PrepFlow;
    use uma_core::ActionIntent;
    use uma_core::{AppConfig, PixelFormat, StateSource, TpRecoveryPolicy};

    pub(super) fn label(text: &str, x: u32, y: u32) -> OcrTextBox {
        OcrTextBox {
            text: text.into(),
            confidence: 0.99,
            rect_px: StageRect {
                x,
                y,
                width: 50,
                height: 20,
            },
        }
    }

    pub(super) fn read(boxes: &[OcrTextBox]) -> crate::PrepObservation {
        let mut pixels = vec![248; 360 * 640 * 4];
        for pixel in pixels[360 * 400 * 4..].as_chunks_mut::<4>().0 {
            pixel.copy_from_slice(&[100, 220, 30, 255]);
        }
        let frame = Frame {
            frame_id: 1,
            captured_at_ms: 0,
            width: 360,
            height: 640,
            format: PixelFormat::Rgba8,
            bytes: pixels.into(),
        };
        let game = StateCommitter::new("t", StateSource::Vision)
            .commit(proposal("drink"))
            .unwrap();
        let scr = screen(SceneId::StaminaRecovery);
        let mut cfg = AppConfig::default();
        cfg.prep.tp_recovery = TpRecoveryPolicy::DrinkOnly;
        let mut ctx = ScenarioContext::new(&game, &scr, &cfg, 0);
        let mapper = ViewportMapper::from_size(360, 640).unwrap();
        bind_stamina(&mut ctx, &frame, &mapper, boxes);
        ctx.prep
    }

    /// The page is closed, and the points come back by themselves.
    pub(super) fn leaves(boxes: &[OcrTextBox]) -> bool {
        let obs = read(boxes);
        assert!(obs.drink.is_none() && obs.stamina_item.is_none() || !obs.drinks_depleted);
        obs.drinks_depleted || obs.carrot_item_present
    }

    pub(super) fn act(boxes: &[OcrTextBox]) -> ActionIntent {
        let cfg = uma_core::PrepConfig { tp_recovery: TpRecoveryPolicy::DrinkOnly, ..Default::default() };
        PrepFlow::decide(SceneId::StaminaRecovery, &cfg, &read(boxes), 12)
    }

    #[test]
    fn drink_only_leaves_a_verified_empty_stock_but_waits_for_an_unreadable_one() {
        let mut list = vec![
            label("回复训练值", 150, 50),
            label("宝石", 80, 120),
            label("使用", 240, 120),
        ];
        assert!(leaves(&list));
        list.extend([
            label("能量饮料30", 80, 210),
            label("持有数量：?", 150, 210),
            label("使用", 240, 210),
        ]);
        assert!(!leaves(&list) && matches!(act(&list), ActionIntent::Wait { .. }));
        list[4] = label("持有数量：０瓶", 150, 210);
        assert!(leaves(&list));
        list.push(label("关闭", 150, 300));
        let close = act(&list);
        assert!(matches!(close, ActionIntent::Tap { x: 175, y: 310, .. }), "{close:?}");
        list.pop();
        list[4].confidence = 0.6;
        assert!(!leaves(&list) && matches!(act(&list), ActionIntent::Wait { .. }));
    }

    /// The dialog itself says which drink it takes and how many.
    #[test]
    fn a_confirmation_needs_a_named_drink_and_one_from_the_stock() {
        type Change = dyn Fn(&mut Vec<OcrTextBox>);
        let dialog = |change: &Change| {
            let mut boxes = vec![
                label("回复训练值", 150, 150), label("能量饮料30", 150, 240), label("使用后训练值回复30点。", 150, 280),
                label("持有数", 80, 380), label("748", 180, 380), label("747", 270, 380),
                label("取消", 80, 340), label("确定", 240, 450),
            ];
            change(&mut boxes);
            act(&boxes)
        };
        assert!(matches!(dialog(&|_| {}), ActionIntent::ConsumableTap { action_key, .. } if action_key == "prep-tp-drink-1-tp30-12"));
        let changes: [&Change; 8] = [
            &|b| b[1].text = "星之果实".into(),
            &|b| b[1].confidence = 0.5,
            &|b| b[5].text = "745".into(),
            &|b| b[5].text = "748".into(),
            &|b| b[5].confidence = 0.5,
            &|b| b[6].text = "关闭".into(),
            &|b| b.push(label("消耗30", 150, 320)),
            &|b| b.push(label("使用", 240, 480)),
        ];
        for (n, change) in changes.into_iter().enumerate() {
            assert!(matches!(dialog(change), ActionIntent::Wait { .. }), "{n}");
        }
    }

    #[test]
    fn a_page_that_asks_for_jewels_carrots_or_money_is_only_ever_closed() {
        let list = [label("回复训练值", 150, 50), label("胡萝卜30", 30, 120), label("使用", 240, 120)];
        assert!(leaves(&list));
        for text in ["消耗30胡萝卜", "前往购买宝石", "宝石不足", "充值"] {
            let mut page = vec![label("使用确认", 150, 50), label(text, 100, 180), label("使用", 240, 440)];
            assert!(leaves(&page) && matches!(act(&page), ActionIntent::Wait { .. }), "{text}");
            page.push(label("取消", 80, 300));
            assert!(matches!(act(&page), ActionIntent::Tap { x: 105, y: 310, .. }), "{text}");
        }
        // A text that is hard to read is looked at again.
        let mut pale = label("充值", 100, 180);
        pale.confidence = 0.5;
        assert!(!leaves(&[pale]));
    }

    #[test]
    fn recovery_gain_does_not_certify_a_full_balance() {
        let gain = label("TP+100", 150, 130);
        let mapper = ViewportMapper::from_size(360, 640).unwrap();
        let current_tp = |boxes: &[OcrTextBox]| observe_tp(&mapper, boxes);
        assert_eq!(current_tp(std::slice::from_ref(&gain)), None);
        assert_eq!(current_tp(&[gain, label("当前TP:99/100", 150, 90)]), Some(99));
    }
}

mod binding {
    use super::super::tests::{b, mk};
    use super::*;
    use crate::runtime_tests::{proposal, screen};
    use crate::StateCommitter;
    use uma_core::{ActionIntent, AppConfig, StateSource};

    #[test]
    fn same_character_needs_complete_outfit_title() {
        let (w, h) = (720, 1280);
        let f = mk(w, h, &[]);
        let mapper = ViewportMapper::from_size(w, h).unwrap();
        let game = StateCommitter::new("t", StateSource::Vision)
            .commit(proposal("outfit"))
            .unwrap();
        let mut cfg = AppConfig::default();
        cfg.prep.trainee_id = Some(42);
        let scr = screen(SceneId::PrepTrainee);
        let mut catalog = GameCatalog::from_parts(vec![], vec![]);
        catalog.set_trainee_cards_for_test(vec![uma_brain::CatalogCard {
            id: 42,
            name: "Ultra☆Marine".into(),
            nickname: String::new(),
            character_id: 1,
            character_name: Some("青竹回忆".into()),
            card_type: None,
            rarity: Some(3),
        }]);
        for (title, expected) in [
            ("", None),
            ("[Ultra]", None),
            ("[Ultra☆Marine", None),
            ("【Ultra☆Marine】", Some(42)),
            // One misread character still names it.
            ("[Ultra☆MarineX]", Some(42)),
            ("[Ultra☆MarineXY]", None),
        ] {
            let controls = ObservedControls {
                prep_ocr_boxes: vec![
                    b("青竹回忆", [0.1, 0.32, 0.3, 0.34], w, h),
                    b(title, [0.1, 0.30, 0.3, 0.32], w, h),
                ],
                ..Default::default()
            };
            let mut ctx = ScenarioContext::new(&game, &scr, &cfg, 0);
            bind_vision_prep(&mut ctx, &f, &mapper, &controls, Some(&catalog));
            assert_eq!(ctx.prep.observed_trainee_id, expected);
            assert!(ctx.prep.trainee_grid.is_none());
        }
    }

    #[test]
    fn the_no_of_a_refusal_is_an_exit() {
        let (w, h) = (720, 1280);
        let frame = mk(w, h, &[]);
        let cfg = AppConfig::default();
        let game = StateCommitter::new("t", StateSource::Vision)
            .commit(proposal("tp"))
            .unwrap();
        let mapper = ViewportMapper::from_size(w, h).unwrap();
        let scr = screen(SceneId::StaminaRecovery);
        let ctrl = ObservedControls {
            prep_ocr_boxes: vec![
                b("训练值不足", [0.3, 0.3, 0.7, 0.34], w, h),
                b("否", [0.2, 0.62, 0.3, 0.68], w, h),
            ],
            ..Default::default()
        };
        let mut ctx = ScenarioContext::new(&game, &scr, &cfg, 0);
        bind_vision_prep(&mut ctx, &frame, &mapper, &ctrl, None);
        let intent = crate::PrepFlow::decide(scr.scene, &cfg.prep, &ctx.prep, 0);
        assert!(matches!(intent, ActionIntent::Tap { x: 180, .. }));
    }
}

/// Places and colours of a recorded parent page. The dim green is that of the start
/// button on a recorded deck without its borrowed card.
#[test]
fn the_automatic_choice_is_for_a_pair_the_game_does_not_accept() {
    use crate::runtime_tests::{proposal, screen};
    let (w, h) = (720, 1280);
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let game = crate::StateCommitter::new("t", uma_core::StateSource::Vision).commit(proposal("parents")).unwrap();
    let scr = screen(SceneId::PrepLegacy);
    let letters = [240, 240, 240, 255];
    for (footer, automatic) in [([146, 209, 20, 255], false), ([91, 125, 13, 255], true)] {
        let frame = tests::mk(w, h, &[
            ([0.30, 0.812, 0.70, 0.872], footer), ([0.45, 0.838, 0.545, 0.850], letters),
            ([0.51, 0.742, 0.93, 0.778], [146, 213, 24, 255]), ([0.67, 0.757, 0.78, 0.764], letters),
        ]);
        let ctrl = ObservedControls {
            continue_button: (!automatic).then_some((360, 1082)),
            prep_ocr_boxes: vec![
                tests::b("选择继承优俊少女", [0.0278, 0.1273, 0.2625, 0.1508], w, h),
                tests::b("自动选择", [0.66, 0.75, 0.79, 0.771], w, h),
                tests::b("继续", [0.44, 0.8297, 0.5542, 0.8578], w, h),
            ],
            ..Default::default()
        };
        for keep in [false, true] {
            let mut cfg = uma_core::AppConfig::default();
            cfg.prep.preserve_current_parents_and_deck = keep;
            let mut ctx = ScenarioContext::new(&game, &scr, &cfg, 0);
            bind_vision_prep(&mut ctx, &frame, &mapper, &ctrl, None);
            let intent = crate::PrepFlow::decide(scr.scene, &cfg.prep, &ctx.prep, 0);
            let expected = match (automatic, keep) {
                (false, false) => "confirm preselected legacy",
                (true, false) => "recommend legacy pair",
                (false, true) => "continue with current parents",
                (true, true) => "preserve setup: parent slot empty",
            };
            assert!(format!("{intent:?}").contains(expected), "{intent:?}");
        }
    }
}

#[path = "stock_tests.rs"]
mod stock;
