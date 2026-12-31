//! The pages after the choice of the trainee: the evolutions of the scenario and the summary.
use super::*;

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

/// From the picture of a player on 28 December: a trainee without an evolution of its own.
#[test]
fn the_scenario_page_shows_what_can_be_ticked_and_how_many() {
    let (w, h) = (720, 1280);
    let (pink, gold, white) = ([255, 185, 225, 255], [255, 205, 90, 255], [250, 250, 250, 255]);
    let page = |first: [u8; 4], second: [u8; 4], left: &str| {
        let (frame, mapper) = mk(w, h, &[
            ([0.0, 0.0, 1.0, 1.0], [241, 241, 241, 255]),
            ([0.165, 0.1050, 0.930, 0.2340], gold), ([0.165, 0.2668, 0.930, 0.3955], first),
            ([0.165, 0.4335, 0.930, 0.5625], gold), ([0.165, 0.5948, 0.930, 0.7235], pink),
            ([0.053, 0.2310, 0.121, 0.2700], white), ([0.053, 0.5590, 0.121, 0.5980], second),
            ([0.08, 0.894, 0.48, 0.955], white), ([0.52, 0.894, 0.92, 0.955], [100, 220, 30, 255]),
        ]);
        observe_skill_evolution(&frame, &mapper, &[
            ocr("剧本技能进化选择", [0.3250, 0.0391, 0.6750, 0.0648], w, h),
            ocr("全神贯注", [0.3417, 0.1141, 0.4778, 0.1367], w, h), ocr("尽我所能！", [0.3417, 0.2758, 0.4972, 0.2984], w, h),
            ocr("抢占先机", [0.3389, 0.4406, 0.4792, 0.4656], w, h), ocr("闪耀的较量", [0.3417, 0.6039, 0.5125, 0.6266], w, h),
            ocr(left, [0.2889, 0.8211, 0.5194, 0.8445], w, h),
            ocr("确定", [0.6639, 0.9094, 0.7778, 0.9398], w, h), ocr("返回", [0.2236, 0.9109, 0.3361, 0.9391], w, h),
        ]).unwrap()
    };
    let seen = |evo: &uma_vision::ObservedSkillEvolution| evo.options.iter()
        .map(|o| (o.label.clone(), o.checked, o.target.0.abs_diff(62) <= 2, o.target.1)).collect::<Vec<_>>();
    let evo = page(pink, white, "还可选择 2 个");
    assert_eq!(evo.scenario_left, Some(2));
    let rows = seen(&evo);
    assert!(matches!(rows.as_slice(), [(a, false, true, y1), (b, false, true, y2)]
        if a == "尽我所能！" && b == "闪耀的较量" && y1.abs_diff(321) <= 4 && y2.abs_diff(741) <= 4), "{rows:?}");
    // The first gold skill has evolved already, the second box is ticked.
    let evo = page([150, 110, 130, 255], [110, 200, 30, 255], "无法选择更多");
    assert_eq!(evo.scenario_left, Some(0));
    assert!(matches!(seen(&evo).as_slice(), [(b, true, true, _)] if b == "闪耀的较量"), "{evo:?}");
    assert!(evo.confirm_tap.is_some() && !evo.has_unreadable_row);
}

/// The summary of the same trainee has only the section of the scenario.
#[test]
fn a_summary_can_begin_with_the_scenario() {
    let (w, h) = (720, 1280);
    let page = |answer: ([f64; 4], [u8; 4]), title: (&str, [f64; 4])| {
        let (frame, mapper) = mk(w, h, &[
            ([0.0, 0.0, 1.0, 1.0], [241, 241, 241, 255]), ([0.045, 0.1242, 0.958, 0.2520], [255, 205, 90, 255]), answer,
            ([0.08, 0.894, 0.48, 0.955], [250, 250, 250, 255]), ([0.52, 0.894, 0.92, 0.955], [100, 220, 30, 255]),
        ]);
        observe_skill_evolution(&frame, &mapper, &[
            ocr("技能进化确认", [0.3681, 0.0383, 0.6347, 0.0664], w, h), ocr("剧本技能进化①", [0.0431, 0.0930, 0.2681, 0.1090], w, h),
            ocr("抢占先机", [0.2194, 0.1313, 0.3569, 0.1531], w, h), ocr(title.0, title.1, w, h),
            ocr("确定", [0.6639, 0.9094, 0.7778, 0.9398], w, h), ocr("取消", [0.2250, 0.9109, 0.3361, 0.9391], w, h),
        ]).unwrap()
    };
    let evolved = page(([0.045, 0.3220, 0.958, 0.4497], [255, 185, 225, 255]), ("闪耀的较量", [0.2194, 0.3310, 0.3800, 0.3530]));
    assert_eq!((evolved.modal_skill_labels.as_slice(), evolved.keeps_all), (["闪耀的较量".to_string()].as_slice(), false));
    let gold = page(([0.045, 0.3220, 0.958, 0.3767], [255; 4]), ("不进化", [0.0611, 0.3380, 0.1722, 0.3622]));
    assert!(gold.keeps_all && gold.modal_skill_labels.is_empty(), "{gold:?}");
}

/// On the 1146x2039 picker a long title reaches x=0.78. The detail icon starts near x=0.88.
#[test]
fn long_evolution_titles_leave_the_choice_and_its_opt_out_intact() {
    for (w, h) in [(720, 1280), (1146, 2039), (1440, 2560)] {
        let page = |right| {
            let (frame, mapper) = mk(w, h, &[
                ([0.0, 0.0, 1.0, 1.0], [241, 241, 241, 255]),
                ([0.145, 0.301, 0.955, 0.431], [255, 175, 222, 255]),
                ([0.322, 0.317, right, 0.320], [103, 63, 55, 255]),
                ([0.874, 0.339, 0.941, 0.390], [250, 250, 250, 255]),
                ([0.145, 0.441, 0.955, 0.503], [255; 4]),
                ([0.065, 0.350, 0.115, 0.380], [250; 4]),
                ([0.065, 0.457, 0.115, 0.487], [250; 4]),
            ]);
            let boxes = [
                ocr("觉醒技能进化选择", [0.325, 0.039, 0.678, 0.065], w, h),
                ocr("前进！世界marvelous计划☆", [0.322, 0.310, 0.786, 0.333], w, h),
                ocr("不进化", [0.158, 0.459, 0.265, 0.484], w, h),
            ];
            observe_skill_evolution(&frame, &mapper, &boxes).unwrap()
        };
        let seen = page(0.810);
        assert!(!seen.has_unreadable_row && seen.evolution_ticked == Some(false), "{seen:?}");
        assert_eq!((seen.options.len(), seen.opt_outs.len()), (1, 1));
        assert_eq!(seen.options[0].label, seen.opt_outs[0].after);
        // A break across the entire card still disqualifies the row.
        let broken = page(0.955);
        assert!(broken.has_unreadable_row && broken.options.is_empty() && broken.opt_outs.is_empty());
    }
}
