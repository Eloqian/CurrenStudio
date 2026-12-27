use std::sync::Arc;
use uma_core::PixelFormat;
use uma_core::{Frame, StageRect, ViewportMapper};
use uma_vision::{
    OcrTextBox, SkillEvolutionHit, observe_skill_evolution, probe_skill_evolution, skill_scan::ScrollbarState,
};

fn mk(w: u32, h: u32, rects: &[([f64; 4], [u8; 4])]) -> (Frame, ViewportMapper) {
    let mut buf = vec![30u8; (w * h * 4) as usize];
    for (n, rgba) in rects {
        let (x0, y0) = ((n[0] * f64::from(w)) as u32, (n[1] * f64::from(h)) as u32);
        let (x1, y1) = ((n[2] * f64::from(w)) as u32, (n[3] * f64::from(h)) as u32);
        for y in y0..y1.min(h) {
            for x in x0..x1.min(w) {
                let i = ((y * w + x) * 4) as usize;
                buf[i..i + 4].copy_from_slice(rgba);
            }
        }
    }
    let frame = Frame {
        frame_id: 1,
        width: w,
        height: h,
        format: PixelFormat::Rgba8,
        captured_at_ms: 0,
        bytes: Arc::from(buf),
    };
    (frame, ViewportMapper::from_size(w, h).unwrap())
}

fn ocr(text: &str, n: [f64; 4], w: u32, h: u32) -> OcrTextBox {
    let (x0, y0) = ((n[0] * f64::from(w)) as u32, (n[1] * f64::from(h)) as u32);
    let (x1, y1) = ((n[2] * f64::from(w)) as u32, (n[3] * f64::from(h)) as u32);
    OcrTextBox {
        text: text.into(),
        confidence: 0.99,
        rect_px: StageRect {
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
        },
    }
}

#[test]
fn observes_evolution_options_checked_and_unchecked_with_skip_button() {
    let (w, h) = (720, 1280);
    let (f, m) = mk(
        w,
        h,
        &[
            ([0.06, 0.29, 0.13, 0.35], [100, 220, 30, 255]),
            ([0.06, 0.43, 0.13, 0.49], [248, 248, 248, 255]),
            ([0.08, 0.88, 0.45, 0.95], [248, 248, 248, 255]),
        ],
    );
    let boxes = vec![
        ocr("技能进化", [0.35, 0.03, 0.65, 0.06], w, h),
        ocr("全身全灵进化", [0.22, 0.30, 0.55, 0.34], w, h),
        ocr("弯道回复进化", [0.22, 0.44, 0.55, 0.48], w, h),
        ocr("跳过", [0.20, 0.90, 0.32, 0.93], w, h),
    ];
    let obs = observe_skill_evolution(&f, &m, &boxes).expect("evo options");
    assert!(!obs.is_confirm_modal);
    assert_eq!(obs.options.len(), 2);
    assert_eq!(
        (obs.options[0].label.as_str(), obs.options[0].checked),
        ("全身全灵进化", true)
    );
    assert_eq!(
        (obs.options[1].label.as_str(), obs.options[1].checked),
        ("弯道回复进化", false)
    );
    assert!(obs.skip_tap.is_some());
    assert!(obs.confirm_tap.is_none());
    assert!(!obs.is_complete_modal);
}

#[test]
fn observes_explicit_evolution_complete_modal_and_rejects_confirm_modal() {
    let (w, h) = (720, 1280);
    // 1-button completion modal with explicit banner + skill label.
    let (f_done, m) = mk(w, h, &[([0.30, 0.68, 0.70, 0.75], [248, 248, 248, 255])]);
    let done_boxes = vec![
        ocr("技能进化完成", [0.30, 0.25, 0.70, 0.30], w, h),
        ocr("全身全灵进化", [0.26, 0.45, 0.74, 0.50], w, h),
        ocr("关闭", [0.43, 0.70, 0.57, 0.73], w, h),
    ];
    let done = observe_skill_evolution(&f_done, &m, &done_boxes).expect("complete modal");
    assert!(done.is_complete_modal);
    assert!(!done.is_confirm_modal);
    assert_eq!(done.modal_skill_labels, vec!["全身全灵进化"]);
    assert!(done.confirm_tap.is_some());
    assert!(matches!(
        probe_skill_evolution(&f_done, &m, &done_boxes),
        Some(SkillEvolutionHit::Confirm(_))
    ));

    // Completion header WITHOUT close button fails closed.
    let no_btn = vec![ocr("技能进化完成", [0.30, 0.25, 0.70, 0.30], w, h)];
    assert!(observe_skill_evolution(&f_done, &m, &no_btn).is_none());

    // 2-button confirm modal is never mistaken for completion modal, and captures modal label.
    let (f_conf, _) = mk(
        w,
        h,
        &[
            ([0.08, 0.68, 0.46, 0.75], [248, 248, 248, 255]),
            ([0.54, 0.68, 0.92, 0.75], [100, 220, 30, 255]),
        ],
    );
    let conf_boxes = vec![
        ocr("技能进化", [0.32, 0.25, 0.68, 0.30], w, h),
        ocr("弯道回复进化", [0.26, 0.45, 0.74, 0.50], w, h),
        ocr("取消", [0.20, 0.70, 0.34, 0.73], w, h),
        ocr("进化", [0.66, 0.70, 0.80, 0.73], w, h),
    ];
    let conf = observe_skill_evolution(&f_conf, &m, &conf_boxes).expect("confirm modal");
    assert!(conf.is_confirm_modal);
    assert!(!conf.is_complete_modal);
    assert_eq!(conf.modal_skill_labels, vec!["弯道回复进化"]);

    // Modal with BOTH white "关闭" and green "确定" fails closed (never treated as completion modal).
    let both_boxes = vec![
        ocr("技能进化完成", [0.30, 0.25, 0.70, 0.30], w, h),
        ocr("关闭", [0.20, 0.70, 0.34, 0.73], w, h),
        ocr("确定", [0.66, 0.70, 0.80, 0.73], w, h),
    ];
    assert!(observe_skill_evolution(&f_conf, &m, &both_boxes).is_none());
}

#[test]
fn modal_retains_duplicates_and_every_uncertain_line_even_over_visible_list_title() {
    let (w, h) = (720, 1280);
    let (frame, mapper) = mk(w, h, &[([0.54, 0.68, 0.92, 0.75], [100, 220, 30, 255])]);
    for title in ["技能进化确认", "技能进化完成"] {
        let mut boxes = vec![
            ocr("技能进化", [0.35, 0.03, 0.65, 0.06], w, h),
            ocr(title, [0.30, 0.25, 0.70, 0.30], w, h),
            ocr("分支甲", [0.26, 0.36, 0.74, 0.39], w, h),
            ocr("分支乙", [0.26, 0.41, 0.74, 0.44], w, h),
            ocr("", [0.26, 0.46, 0.74, 0.49], w, h),
            ocr("分支甲", [0.26, 0.51, 0.74, 0.54], w, h),
            ocr("消耗控制", [0.26, 0.56, 0.74, 0.59], w, h),
            ocr("确定", [0.66, 0.70, 0.80, 0.73], w, h),
        ];
        boxes[2].confidence = 0.80;
        boxes[3].confidence = 0.79;
        boxes.reverse();
        let obs = observe_skill_evolution(&frame, &mapper, &boxes).unwrap();
        assert_eq!(obs.is_confirm_modal, title == "技能进化确认");
        assert_eq!(obs.is_complete_modal, title == "技能进化完成");
        assert_eq!(obs.modal_skill_labels, ["分支甲", "", "", "分支甲", "消耗控制"]);
        assert!(obs.options.is_empty());
    }
}

#[test]
fn disabled_only_scrollable_page_is_an_evolution_screen_without_a_tap() {
    let (w, h) = (720, 1280);
    let (frame, mapper) = mk(
        w,
        h,
        &[
            ([0.965, 0.21, 0.98, 0.83], [208, 208, 208, 255]),
            ([0.965, 0.22, 0.98, 0.29], [123, 121, 140, 255]),
        ],
    );
    let boxes = [
        ocr("技能进化", [0.35, 0.03, 0.65, 0.06], w, h),
        ocr("分支甲", [0.22, 0.30, 0.45, 0.34], w, h),
        ocr("锁定", [0.51, 0.30, 0.72, 0.34], w, h),
        ocr("确定", [0.66, 0.90, 0.78, 0.93], w, h),
    ];
    let obs = observe_skill_evolution(&frame, &mapper, &boxes).unwrap();
    assert_eq!(obs.disabled_labels, ["分支甲"]);
    assert!(obs.options.is_empty());
    assert!(obs.list_rect_px.is_some());
    assert_eq!(
        obs.scrollbar,
        ScrollbarState::Bar {
            at_top: true,
            at_bottom: false
        }
    );
    assert!(!obs.verified_list_end());
    assert!(obs.is_evolution_screen());
    assert_eq!(probe_skill_evolution(&frame, &mapper, &boxes), None);
    assert!(observe_skill_evolution(&frame, &mapper, &boxes[1..]).is_none());
}

#[test]
fn disabled_rows_and_unknown_evidence_are_distinct_from_list_end() {
    let (w, h) = (720, 1280);
    let mut boxes = [
        ocr("技能进化", [0.35, 0.03, 0.65, 0.06], w, h),
        ocr("分支甲", [0.22, 0.30, 0.45, 0.34], w, h),
        ocr("条件不足", [0.51, 0.30, 0.72, 0.34], w, h),
        ocr("分支乙", [0.22, 0.44, 0.55, 0.48], w, h),
    ];
    let (last, mapper) = mk(
        w,
        h,
        &[
            ([0.06, 0.29, 0.13, 0.35], [248, 248, 248, 255]),
            ([0.06, 0.43, 0.13, 0.49], [248, 248, 248, 255]),
            ([0.965, 0.21, 0.98, 0.83], [208, 208, 208, 255]),
            ([0.965, 0.75, 0.98, 0.82], [123, 121, 140, 255]),
        ],
    );
    let read = |rows: &[OcrTextBox]| observe_skill_evolution(&last, &mapper, rows).unwrap();
    assert!(!read(&boxes[..1]).verified_list_end());
    // A second visible checkbox with no OCR title prevents a false list end.
    assert!(!read(&boxes[..3]).verified_list_end());
    let (only_locked, _) = mk(
        w,
        h,
        &[
            ([0.06, 0.29, 0.13, 0.35], [248, 248, 248, 255]),
            ([0.965, 0.21, 0.98, 0.83], [208, 208, 208, 255]),
            ([0.965, 0.75, 0.98, 0.82], [123, 121, 140, 255]),
        ],
    );
    assert!(
        observe_skill_evolution(&only_locked, &mapper, &boxes[..3])
            .unwrap()
            .verified_list_end()
    );
    let bottom = read(&boxes);
    assert_eq!(bottom.options.len(), 1);
    assert_eq!(bottom.options[0].label, "分支乙");
    assert!(bottom.verified_list_end());
    assert!(bottom.skip_tap.is_none());

    for subtitle in ["条件达成", "可进化", "条件已达成", "已达成"] {
        let mut rows = boxes.to_vec();
        rows.push(ocr(subtitle, [0.22, 0.49, 0.45, 0.51], w, h));
        let with_status = read(&rows);
        assert_eq!(with_status, bottom);
        rows.last_mut().unwrap().confidence = 0.79;
        let weak = read(&rows);
        assert!(weak.has_unreadable_row && weak.options.is_empty());
    }
    boxes[3].confidence = 0.5;
    let weak = read(&boxes);
    assert!(weak.has_unreadable_row && !weak.verified_list_end());
    assert!(weak.options.is_empty());

    let (occluded, _) = mk(w, h, &[]);
    let header = observe_skill_evolution(&occluded, &mapper, &boxes[..1]).unwrap();
    assert!(!header.is_evolution_screen());
    let unknown = observe_skill_evolution(&occluded, &mapper, &boxes[..3]).unwrap();
    assert!(unknown.is_evolution_screen());
    assert_eq!(unknown.scrollbar, ScrollbarState::Unknown);
    assert!(!unknown.verified_list_end());
}

#[test]
fn dual_evolution_uses_checkbox_titles_and_reads_the_offset_scrollbar() {
    for (w, h) in [(720, 1280), (1080, 1920)] {
        let (f, m) = mk(
            w,
            h,
            &[
                ([0.06, 0.29, 0.13, 0.35], [100, 220, 30, 255]),
                ([0.06, 0.52, 0.13, 0.58], [248, 248, 248, 255]),
                ([0.9623, 0.21, 0.9683, 0.83], [208, 208, 208, 255]),
                ([0.9623, 0.22, 0.9683, 0.29], [123, 121, 140, 255]),
            ],
        );
        let boxes = [
            ocr("技能进化", [0.35, 0.03, 0.65, 0.06], w, h),
            ocr("王牌较量", [0.22, 0.26, 0.54, 0.28], w, h),
            ocr("正面较量", [0.22, 0.29, 0.54, 0.32], w, h),
            ocr("在比赛终盘速度提升", [0.26, 0.325, 0.72, 0.345], w, h),
            ocr("进化条件", [0.19, 0.36, 0.55, 0.39], w, h),
            ocr("胜利两次", [0.22, 0.4, 0.63, 0.43], w, h),
            ocr("短途", [0.22, 0.52, 0.32, 0.55], w, h),
            ocr("齿轮", [0.33, 0.522, 0.45, 0.552], w, h),
            ocr("提升加速力", [0.26, 0.554, 0.72, 0.58], w, h),
            ocr("进化条件", [0.19, 0.6, 0.55, 0.63], w, h),
        ];
        let obs = observe_skill_evolution(&f, &m, &boxes).unwrap();
        assert_eq!(
            obs.options
                .iter()
                .map(|o| (o.label.as_str(), o.checked))
                .collect::<Vec<_>>(),
            [("正面较量", true), ("短途齿轮", false)]
        );
        assert!(!obs.has_unreadable_row);
        assert_eq!(
            obs.scrollbar,
            ScrollbarState::Bar {
                at_top: true,
                at_bottom: false
            }
        );
    }
}

#[test]
fn skip_requires_both_buttons_and_never_owns_a_price_or_an_evolution_pair() {
    let (w, h) = (720, 1280);
    let (f, m) = mk(
        w,
        h,
        &[
            ([0.08, 0.68, 0.46, 0.75], [248, 248, 248, 255]),
            ([0.54, 0.68, 0.92, 0.75], [100, 220, 30, 255]),
        ],
    );
    let mut boxes = vec![
        ocr("技能进化", [0.32, 0.25, 0.68, 0.30], w, h),
        ocr("即将放弃技能进化", [0.26, 0.45, 0.74, 0.50], w, h),
        ocr("确定", [0.66, 0.70, 0.80, 0.73], w, h),
    ];
    assert!(observe_skill_evolution(&f, &m, &boxes).is_none());
    boxes.push(ocr("取消", [0.20, 0.70, 0.34, 0.73], w, h));
    let obs = observe_skill_evolution(&f, &m, &boxes).unwrap();
    assert!(obs.is_skip_confirm_modal && !obs.is_confirm_modal);
    assert_eq!(
        probe_skill_evolution(&f, &m, &boxes),
        obs.confirm_tap.map(SkillEvolutionHit::Skip)
    );
    for extra in ["消耗100点", "旧技能→新技能"] {
        boxes.push(ocr(extra, [0.26, 0.52, 0.74, 0.56], w, h));
        assert!(observe_skill_evolution(&f, &m, &boxes).is_none());
        boxes.pop();
    }
}

#[test]
fn the_final_result_card_is_read_with_and_without_its_exclamation_mark() {
    let (w, h) = (720, 1280);
    let (frame, mapper) = mk(w, h, &[([0.93, 0.74, 0.99, 0.80], [250, 130, 200, 255])]);
    for heading in ["技能进化！", "技能进化"] {
        let boxes = [
            ocr(heading, [0.040, 0.655, 0.408, 0.723], w, h),
            ocr("异次元的逃亡者", [0.104, 0.669, 0.914, 0.816], w, h),
            ocr("点击", [0.443, 0.920, 0.568, 0.959], w, h),
        ];
        let obs = observe_skill_evolution(&frame, &mapper, &boxes).expect(heading);
        assert!(obs.is_reveal && obs.confirm_tap.is_some());
        assert_eq!(obs.modal_skill_labels, ["异次元的逃亡者"]);
    }
}

/// Recorded on 24 December after a gold skill was bought: places, colours and confidences.
#[test]
fn the_evolution_of_a_bought_gold_skill_is_offered_under_its_own_heading() {
    let (w, h) = (720, 1280);
    let page = |heading: &str, title_confidence: f32| {
        let (frame, mapper) = mk(w, h, &[
            ([0.0, 0.0, 1.0, 1.0], [241, 241, 241, 255]),
            ([0.15, 0.302, 0.955, 0.429], [255, 175, 222, 255]),
            ([0.065, 0.350, 0.115, 0.380], [250, 250, 250, 255]),
            ([0.08, 0.894, 0.48, 0.955], [250, 250, 250, 255]),
        ]);
        let mut title = ocr("饿狼獠牙", [0.3236, 0.3102, 0.4597, 0.3328], w, h);
        title.confidence = title_confidence;
        let boxes = [
            ocr(heading, [0.3264, 0.0391, 0.6778, 0.0648], w, h),
            ocr("全神贯注", [0.2194, 0.1313, 0.3569, 0.1531], w, h),
            title,
            ocr("在最后冲刺阶段的关键时刻", [0.3208, 0.3438, 0.6625, 0.3648], w, h),
            ocr("不进化或进行剧本进化", [0.1597, 0.4742, 0.4958, 0.4945], w, h),
            ocr("取消", [0.2250, 0.9109, 0.3375, 0.9391], w, h),
            ocr("确定", [0.6639, 0.9109, 0.7764, 0.9391], w, h),
        ];
        observe_skill_evolution(&frame, &mapper, &boxes).unwrap()
    };
    let evo = page("觉醒技能进化选择", 0.824);
    assert!(!evo.has_unreadable_row, "{evo:?}");
    let [option] = evo.options.as_slice() else { panic!("{evo:?}") };
    assert_eq!((option.label.as_str(), option.checked), ("饿狼獠牙", false));
    assert!(option.target.0.abs_diff(64) <= 3 && option.target.1.abs_diff(467) <= 6, "{option:?}");
    // The dark 确定 is no way on yet.
    assert!(evo.confirm_tap.is_none() && evo.skip_tap.is_none());
    assert_eq!(page("技能进化选择", 0.98).options, evo.options);
    assert!(page("觉醒技能进化选择", 0.5).has_unreadable_row);
}

/// Recorded behind the page above: the skill is evolved already, so its row is grey.
#[test]
fn the_scenario_page_can_be_left_both_ways_without_a_choice() {
    let (w, h) = (720, 1280);
    let (frame, mapper) = mk(w, h, &[
        ([0.0, 0.0, 1.0, 1.0], [241, 241, 241, 255]),
        ([0.14, 0.095, 0.955, 0.41], [150, 150, 152, 255]),
        ([0.08, 0.894, 0.48, 0.955], [250, 250, 250, 255]),
        ([0.52, 0.894, 0.92, 0.955], [100, 220, 30, 255]),
    ]);
    let boxes = [
        ocr("剧本技能进化选择", [0.3250, 0.0391, 0.6750, 0.0648], w, h),
        ocr("全神贯注", [0.3417, 0.1141, 0.4778, 0.1367], w, h),
        ocr("尽我所能！", [0.3417, 0.2758, 0.4972, 0.2984], w, h),
        ocr("重置", [0.8500, 0.8187, 0.9333, 0.8406], w, h),
        ocr("无法选择更多", [0.3028, 0.8203, 0.5069, 0.8430], w, h),
        ocr("请选择进化技能", [0.3819, 0.8570, 0.6208, 0.8781], w, h),
        ocr("确定", [0.6639, 0.9094, 0.7778, 0.9398], w, h),
        ocr("返回", [0.2236, 0.9117, 0.3347, 0.9375], w, h),
    ];
    let evo = observe_skill_evolution(&frame, &mapper, &boxes).unwrap();
    assert!(evo.is_scenario_page && evo.is_evolution_screen(), "{evo:?}");
    assert!(evo.confirm_tap.is_some_and(|p| p.0 > 360) && evo.skip_tap.is_some_and(|p| p.0 < 360));
    assert!(evo.options.is_empty());
}

/// Recorded after 确定 on the scenario page. The page behind it is blurred.
#[test]
fn the_question_about_the_scenario_evolution_is_a_page_of_the_same_way() {
    let (w, h) = (720, 1280);
    let (frame, mapper) = mk(w, h, &[
        ([0.0, 0.0, 1.0, 1.0], [241, 241, 241, 255]),
        ([0.08, 0.622, 0.48, 0.684], [250, 250, 250, 255]),
        ([0.52, 0.622, 0.92, 0.684], [100, 220, 30, 255]),
    ]);
    let boxes = [
        ocr("剧本技能进化确认", [0.3250, 0.3109, 0.6750, 0.3367], w, h),
        ocr("尚未选择进化剧本技能，", [0.3181, 0.4242, 0.6639, 0.4445], w, h),
        ocr("确定要完成养成吗？", [0.3542, 0.4492, 0.6458, 0.4695], w, h),
        ocr("今后不再弹出该提示", [0.3944, 0.5422, 0.6986, 0.5680], w, h),
        ocr("该内容随时可在选项进行更改", [0.3083, 0.5844, 499. / 720., 0.6055], w, h),
        ocr("确定", [0.6639, 0.6375, 0.7778, 0.6680], w, h),
        ocr("取消", [0.2250, 0.6383, 0.3361, 0.6687], w, h),
    ];
    let evo = observe_skill_evolution(&frame, &mapper, &boxes).unwrap();
    assert!(evo.is_scenario_page && !evo.is_confirm_modal && !evo.is_complete_modal, "{evo:?}");
    assert!(evo.confirm_tap.is_some_and(|p| p.0 > 360) && evo.skip_tap.is_some_and(|p| p.0 < 360));
}

/// Recorded on 25 December: two chosen skills push the scenario section over the edge.
#[test]
fn a_confirmation_longer_than_the_page_is_read_up_to_the_scenario_section() {
    let (w, h) = (720, 1280);
    let page = |thumb: [f64; 2], section: &str| {
        let (frame, mapper) = mk(w, h, &[
            ([0.0, 0.0, 1.0, 1.0], [241, 241, 241, 255]),
            ([0.045, 0.3020, 0.958, 0.4297], [255, 200, 235, 255]),
            ([0.045, 0.6562, 0.958, 0.7836], [255, 200, 235, 255]),
            ([0.9623, 0.0898, 0.9683, 0.8000], [208, 208, 208, 255]),
            ([0.9623, thumb[0], 0.9683, thumb[1]], [123, 121, 140, 255]),
            ([0.08, 0.894, 0.48, 0.955], [250, 250, 250, 255]),
            ([0.52, 0.894, 0.92, 0.955], [100, 220, 30, 255]),
        ]);
        let boxes = [
            ocr("技能进化确认", [0.3681, 0.0383, 0.6347, 0.0664], w, h),
            ocr("迅疾如风", [0.2194, 0.1313, 0.3569, 0.1531], w, h),
            ocr("一刀两断", [0.2194, 0.3102, 0.3583, 0.3328], w, h),
            ocr("全神贯注", [0.2194, 0.4852, 0.3569, 0.5078], w, h),
            ocr("饿狼獠牙", [0.2194, 0.6641, 0.3569, 0.6867], w, h),
            ocr(section, [0.0431, 0.7950, 0.2681, 0.8110], w, h),
            ocr("确定", [0.6639, 0.9094, 0.7778, 0.9398], w, h),
            ocr("取消", [0.2250, 0.9109, 0.3361, 0.9391], w, h),
        ];
        observe_skill_evolution(&frame, &mapper, &boxes)
    };
    let evo = page([0.0898, 0.5730], "剧本技能进化").unwrap();
    assert!(evo.is_confirm_modal && evo.confirm_tap.is_some_and(|p| p.0 > 360), "{evo:?}");
    assert_eq!(evo.modal_skill_labels, ["一刀两断", "饿狼獠牙"]);
    // More could follow, or something could be above.
    assert!(page([0.0898, 0.5730], "技能进化③").is_none());
    assert!(page([0.3000, 0.7900], "剧本技能进化").is_none());
}

/// Recorded on 25 December: two gold skills, scrolled to the end. The second 不进化 has a notice above its words.
#[test]
fn every_gold_skill_of_the_picker_offers_to_stay_as_it_is() {
    let (w, h) = (720, 1280);
    let field = |y: [f64; 2]| [0.15, y[0], 0.952, y[1]];
    let (pink, white, radio) = ([255, 175, 222, 255], [255; 4], [250, 250, 250, 255]);
    let button = |y: f64| [0.065, y - 0.015, 0.115, y + 0.015];
    let (frame, mapper) = mk(w, h, &[
        ([0.0, 0.0, 1.0, 1.0], [241, 241, 241, 255]),
        (field([0.1516, 0.2789]), pink), (field([0.2906, 0.3524]), white),
        (field([0.5820, 0.7094]), pink), (field([0.7211, 0.7829]), white),
        (button(0.2156), radio), (button(0.3219), radio), (button(0.6461), radio), (button(0.7523), [100, 220, 30, 255]),
        ([0.08, 0.894, 0.48, 0.955], radio),
    ]);
    let boxes = [
        ocr("觉醒技能进化选择", [0.3250, 0.0391, 0.6778, 0.0648], w, h),
        ocr("一刀两断", [0.3250, 0.1602, 0.4625, 0.1828], w, h),
        ocr("不进化", [0.1569, 0.3109, 0.2653, 0.3352], w, h),
        ocr("全神贯注", [0.2194, 0.4094, 0.3583, 0.4344], w, h),
        ocr("饿狼獠牙", [0.3236, 0.5891, 0.4597, 0.6133], w, h),
        ocr("该技能也可进行剧本进化", [0.1806, 0.7328, 0.5431, 0.7516], w, h),
        ocr("不进化或进行剧本进化", [0.1583, 0.7523, 0.4972, 0.7758], w, h),
        ocr("取消", [0.2250, 0.9109, 0.3375, 0.9391], w, h),
    ];
    let evo = observe_skill_evolution(&frame, &mapper, &boxes).unwrap();
    assert!(!evo.has_unreadable_row && evo.options.len() == 2, "{evo:?}");
    let seen: Vec<_> = evo.opt_outs.iter().map(|o| (o.after.as_str(), o.checked, o.target)).collect();
    let [(first, false, (64, y1)), (second, true, (64, y2))] = seen[..] else { panic!("{evo:?}") };
    assert_eq!((first, second), ("一刀两断", "饿狼獠牙"));
    assert!((408..=416).contains(&y1) && (959..=967).contains(&y2), "{seen:?}");
}
