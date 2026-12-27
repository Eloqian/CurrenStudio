//! Texts and places of recorded pages, read by the real recogniser at 720x1280, unless a page says otherwise.
use super::*;
use uma_core::PixelFormat;

const W: u32 = 720;
const H: u32 = 1280;
type Place = [f64; 4];
const GREEN: [u8; 3] = [120, 201, 11];
const WHITE: [u8; 3] = [250, 250, 250];

fn rect([x0, y0, x1, y1]: Place) -> StageRect {
    let at = |v: f64, size: u32| (v * f64::from(size)).round() as u32;
    StageRect { x: at(x0, W), y: at(y0, H), width: at(x1, W) - at(x0, W), height: at(y1, H) - at(y0, H) }
}

fn read(paints: &[(Place, [u8; 3])], texts: &[(&str, f32, Place)]) -> (Frame, ViewportMapper, Vec<OcrTextBox>) {
    let mut bytes = [90, 90, 90, 255].repeat((W * H) as usize);
    for (place, color) in paints {
        let r = rect(*place);
        for y in r.y..r.y + r.height {
            for x in r.x..r.x + r.width {
                bytes[4 * (y * W + x) as usize..][..3].copy_from_slice(color);
            }
        }
    }
    let boxes = texts.iter().map(|&(text, confidence, place)| OcrTextBox { text: text.into(), confidence, rect_px: rect(place) });
    let frame = Frame { frame_id: 1, captured_at_ms: 0, width: W, height: H, format: PixelFormat::Rgba8, bytes: bytes.into() };
    (frame, ViewportMapper::from_size(W, H).unwrap(), boxes.collect())
}

fn running_dialog(time: &'static str) -> (Frame, ViewportMapper, Vec<OcrTextBox>) {
    read(
        &[([0.012, 0.345, 0.988, 0.705], WHITE), ([0.09, 0.625, 0.475, 0.68], WHITE), ([0.525, 0.625, 0.91, 0.68], GREEN)],
        &[
            ("自主训练养成", 0.999, [0.3694, 0.3102, 0.6361, 0.3383]), ("删除数据", 0.998, [0.8, 0.3719, 0.9208, 0.3937]),
            ("养成中的优俊少女", 0.996, [0.575, 0.407, 0.8139, 0.4281]), ("自主训练中··", 0.848, [0.075, 0.543, 0.4, 0.5852]),
            (time, 0.937, [0.6583, 0.5445, 0.8708, 0.5656]), ("剩余时间", 0.998, [0.4625, 0.5547, 0.5722, 0.5742]),
            ("取消", 1.0, [0.2236, 0.6383, 0.3389, 0.6687]), ("前往养成", 0.995, [0.6389, 0.6398, 0.8028, 0.6672]),
            ("自主训练中", 1.0, [0.6778, 0.7586, 0.8458, 0.782]),
        ],
    )
}

#[test]
fn the_dialog_gives_its_time_and_two_buttons_and_never_the_deletion() {
    for (time, secs) in [("①还有0:35:58", Some(2158)), ("还有0：00：00", Some(0)), ("还有0:75:00", None), ("还有8:35:58", None), ("还有0:3", None)] {
        let (frame, mapper, boxes) = running_dialog(time);
        let Some(OfficialPage::Dialog { remaining_secs, cancel, open }) = dialog(&frame, &mapper, &boxes) else { panic!("{time}") };
        assert_eq!(remaining_secs, secs, "{time}");
        assert_eq!((cancel, open), (Some((202, 836)), Some((519, 836))));
    }
    // The clock of the bar behind the dialog is no time of the career.
    let (frame, mapper, mut boxes) = running_dialog("还有");
    boxes.push(OcrTextBox { text: "剩余0:14:41".into(), confidence: 0.95, rect_px: rect([0.61, 0.027, 0.8, 0.048]) });
    assert!(matches!(dialog(&frame, &mapper, &boxes), Some(OfficialPage::Dialog { remaining_secs: None, .. })));
    // The time as its own piece on the same line.
    boxes.push(OcrTextBox { text: "0:35:58".into(), confidence: 0.95, rect_px: rect([0.875, 0.5445, 0.96, 0.5656]) });
    assert!(matches!(dialog(&frame, &mapper, &boxes), Some(OfficialPage::Dialog { remaining_secs: Some(2158), .. })));
    for missing in ["自主训练养成", "前往养成"] {
        let (frame, mapper, mut boxes) = running_dialog("还有0:35:58");
        boxes.retain(|b| b.text != missing);
        assert_eq!(dialog(&frame, &mapper, &boxes), None, "{missing}");
    }
}

#[test]
fn only_the_whole_text_of_the_bubble_counts() {
    for (text, page) in [
        ("自主训练中", Some(OfficialPage::HomeRunning)), ("自主训练养成完成", Some(OfficialPage::HomeFinished)),
        ("自主训练", None), ("养成结束前", None), ("因子确定前", None), ("自主训练养成中无法使用", None),
    ] {
        let (frame, mapper, boxes) = read(&[], &[(text, 1.0, [0.6778, 0.7586, 0.8458, 0.782]), ("养成", 0.98, [0.76, 0.835, 0.94, 0.881])]);
        assert_eq!(home_bubble(&frame, &mapper, &boxes), page, "{text}");
    }
}

/// The left tab is recorded. On the right one the texts are those of the client, the circles stand
/// where an older script taps them, and their colours are an assumption.
fn start_page(automatic: bool, chosen: Option<usize>) -> (Frame, ViewportMapper, Vec<OcrTextBox>) {
    let (left, right) = if automatic { (WHITE, GREEN) } else { (GREEN, WHITE) };
    let mut paints = vec![
        ([0.012, 0.075, 0.988, 0.97], WHITE), ([0.024, 0.1539, 0.4986, 0.1844], left), ([0.4986, 0.1539, 0.976, 0.1844], right),
    ];
    let mut texts = vec![
        ("最终确认", 0.999, [0.4111, 0.0375, 0.5903, 0.0672]), ("普通养成", 0.993, [0.1972, 0.1562, 0.3347, 0.1812]),
        ("自主训练养成", 1.0, [0.6375, 0.1578, 0.8417, 0.1805]),
    ];
    if automatic {
        texts.push(("自主训练方针", 0.99, [0.045, 0.36, 0.22, 0.38]));
        for (n, second) in ["平衡", "耐力", "短途赛"].into_iter().enumerate() {
            let left = 0.17 + 0.30 * n as f64;
            paints.push(([left - 0.09, 0.405, left - 0.03, 0.435], if chosen == Some(n) { GREEN } else { [222, 222, 226] }));
            texts.push(("重视", 0.99, [left, 0.397, left + 0.06, 0.417]));
            texts.push((second, 0.99, [left, 0.421, left + 0.03 * second.chars().count() as f64, 0.441]));
        }
    }
    read(&paints, &texts)
}

#[test]
fn the_green_tab_is_the_active_one() {
    for automatic in [false, true] {
        let (frame, mapper, boxes) = start_page(automatic, Some(0));
        let Some(OfficialPage::Start(tabs)) = start_tabs(&frame, &mapper, &boxes) else { panic!() };
        assert_eq!(tabs.active, Some(if automatic { CareerTab::Automatic } else { CareerTab::Manual }));
        assert!(tabs.manual.0.abs_diff(191) <= 2 && tabs.automatic.0.abs_diff(532) <= 2 && tabs.automatic.1.abs_diff(216) <= 2);
        assert_eq!(tabs.policies.len(), if automatic { 3 } else { 0 });
    }
    let (_, mapper, boxes) = start_page(false, None);
    let (grey, ..) = read(&[], &[]);
    assert!(matches!(start_tabs(&grey, &mapper, &boxes), Some(OfficialPage::Start(StartTabs { active: None, .. }))));
    assert_eq!(start_tabs(&grey, &mapper, &boxes[..2]), None);
}

#[test]
fn one_green_circle_among_three_is_the_policy() {
    use OfficialPolicy::*;
    for (chosen, policy) in [(Some(0), Some(Balanced)), (Some(1), Some(Stamina)), (Some(2), Some(Sprint)), (None, None)] {
        let (frame, mapper, mut boxes) = start_page(true, chosen);
        let Some(OfficialPage::Start(tabs)) = start_tabs(&frame, &mapper, &boxes) else { panic!() };
        assert_eq!(tabs.policy, policy);
        for ((read, at), (expected, x)) in tabs.policies.iter().zip([(Balanced, 79), (Stamina, 295), (Sprint, 511)]) {
            assert_eq!(*read, expected);
            assert!(at.0.abs_diff(x) <= 3 && at.1.abs_diff(536) <= 3, "{at:?}");
        }
        // A missing label says nothing about the choice.
        boxes.retain(|b| b.text != "耐力");
        let Some(OfficialPage::Start(tabs)) = start_tabs(&frame, &mapper, &boxes) else { panic!() };
        assert_eq!((tabs.policy, tabs.policies.len()), (None, 2));
    }
}

#[test]
fn the_calendar_and_the_answer_to_a_loaded_plan_are_read() {
    let close = ("关闭", 1.0, [0.4417, 0.9094, 0.5583, 0.9398]);
    let (frame, mapper, boxes) = read(
        &[([0.30, 0.895, 0.70, 0.955], WHITE), ([0.69, 0.83, 0.98, 0.87], GREEN)],
        &[("参赛计划", 1.0, [0.41, 0.036, 0.59, 0.067]), ("我的参赛计划", 1.0, [0.775, 0.8375, 0.961, 0.8625]), close],
    );
    assert_eq!(dialog(&frame, &mapper, &boxes), Some(OfficialPage::RacePlan { stored: Some((625, 1088)), close: Some((360, 1183)) }));
    let done = [
        ("参加的赛事设定完成", 0.995, [0.3014, 0.3102, 0.7028, 0.3391]), ("已读取我的参赛计划", 0.997, [0.3514, 0.4070, 0.6514, 0.4281]),
        ("和目标赛事在同一回合举办的赛事", 0.992, [0.1153, 0.5195, 0.6236, 0.5406]), ("关闭", 1.0, [0.4417, 0.6367, 0.5583, 0.6695]),
    ];
    let white = [([0.30, 0.625, 0.70, 0.68], WHITE)];
    let (frame, mapper, boxes) = read(&white, &done);
    assert_eq!(dialog(&frame, &mapper, &boxes), Some(OfficialPage::PlanLoaded { close: Some((360, 836)) }));
    assert_eq!(dialog(&frame, &mapper, &boxes[1..]), None);
}

/// 保存至这里 stands right above 启用 and would replace the player's plan.
#[test]
fn each_stored_plan_has_its_own_load_button_and_never_the_save_button() {
    let mut paints = vec![([0.30, 0.895, 0.70, 0.955], WHITE)];
    let mut texts = vec![("我的参赛计划", 1.0, [0.37, 0.038, 0.63, 0.066]), ("我的参赛计划", 1.0, [0.02, 0.291, 0.18, 0.311]),
        ("当前自动读取的计划", 1.0, [0.043, 0.845, 0.306, 0.861]), ("我的参赛计划2", 1.0, [0.332, 0.847, 0.526, 0.864]),
        ("关闭", 1.0, [0.4417, 0.909, 0.5583, 0.940])];
    for (name, top) in [("我的参赛计划1", 0.348), ("我的参赛计划2", 0.587)] {
        paints.extend([([0.73, top + 0.028, 0.93, top + 0.070], WHITE), ([0.73, top + 0.082, 0.93, top + 0.124], GREEN)]);
        texts.extend([(name, 1.0, [0.07, top, 0.26, top + 0.021]), ("保存至这里", 1.0, [0.75, top + 0.040, 0.91, top + 0.061]),
            ("启用", 1.0, [0.79, top + 0.093, 0.88, top + 0.117])]);
    }
    let plans = |boxes: &[OcrTextBox], frame: &Frame, mapper: &ViewportMapper| match dialog(frame, mapper, boxes) {
        Some(OfficialPage::StoredPlans { plans, close: Some((360, 1183)), list }) if list.upper.1 < list.lower.1 =>
            plans.into_iter().map(|p| (p.number, p.load.map(|at| at.1))).collect::<Vec<_>>(),
        page => panic!("{page:?}"),
    };
    let (frame, mapper, mut boxes) = read(&paints, &texts);
    assert_eq!(plans(&boxes, &frame, &mapper), [(1, Some(579)), (2, Some(885))]);
    // Without its own button a plan borrows neither the save button nor that of its neighbour.
    let at = boxes.iter().position(|b| b.text == "启用").unwrap();
    boxes.remove(at);
    assert_eq!(plans(&boxes, &frame, &mapper), [(1, None), (2, Some(885))]);
}

/// 25 Dec, over the page of the start.
#[test]
fn the_question_about_the_race_plan_names_its_plan() {
    let paints = [([0.085, 0.622, 0.475, 0.68], WHITE), ([0.525, 0.622, 0.915, 0.68], GREEN)];
    let texts = [
        ("“我的参赛计划”读取确认", 0.998, [0.2375, 0.3055, 0.7681, 0.3391]), ("我的参赛计划2", 0.993, [0.1375, 0.3789, 0.3417, 0.4]),
        ("22", 1.0, [0.7625, 0.4125, 0.8042, 0.4297]), ("预约数", 0.998, [0.2111, 0.4922, 0.2944, 0.5117]),
        ("确定要读取“我的参赛计划”吗？", 0.994, [0.2472, 0.5609, 0.7389, 0.5828]),
        ("确定", 1.0, [0.6639, 0.6375, 0.775, 0.668]), ("取消", 1.0, [0.2236, 0.6391, 0.3361, 0.6672]),
    ];
    let (frame, mapper, mut boxes) = read(&paints, &texts);
    let question = |number| Some(OfficialPage::RacePlanQuestion { number, accept: Some((518, 835)), cancel: Some((201, 836)) });
    assert_eq!(dialog(&frame, &mapper, &boxes), question(Some(2)));
    boxes.remove(1);
    assert_eq!(dialog(&frame, &mapper, &boxes), question(None));
}

/// 25 Dec: 启用 while other races are booked. The button has the same word as those of the list.
#[test]
fn the_question_before_the_races_are_replaced_names_its_plan() {
    let paints = [([0.085, 0.69, 0.475, 0.745], WHITE), ([0.525, 0.69, 0.915, 0.745], GREEN)];
    let texts = [
        ("覆盖并保存", 0.999, [0.3889, 0.2422, 0.6139, 0.2703]), ("当前比赛预约信息将被覆盖。是否确认执行？", 0.99, [0.1611, 0.2969, 0.825, 0.3172]),
        ("我的参赛计划1", 0.99, [0.1417, 0.3305, 0.3417, 0.3477]), ("当前设定的赛事", 0.99, [0.1417, 0.5055, 0.3417, 0.5219]),
        ("取消", 1.0, [0.2264, 0.7, 0.3347, 0.7281]), ("启用", 1.0, [0.6667, 0.7, 0.7722, 0.7281]),
    ];
    let (frame, mapper, boxes) = read(&paints, &texts);
    let Some(OfficialPage::PlanOverwrite { number: Some(1), accept: Some(yes), cancel: Some(no) }) = dialog(&frame, &mapper, &boxes) else {
        panic!("{:?}", dialog(&frame, &mapper, &boxes))
    };
    assert_eq!((yes.0, no.0), (518, 202));
}

/// Never recorded: client texts in the usual frame of a dialog.
#[test]
fn unrecorded_dialogs_are_bound_by_their_whole_client_text() {
    let paints = [([0.012, 0.345, 0.988, 0.705], WHITE), ([0.09, 0.625, 0.475, 0.68], WHITE), ([0.525, 0.625, 0.91, 0.68], GREEN)];
    let (left, right) = ([0.2236, 0.6383, 0.3389, 0.6687], [0.6639, 0.6398, 0.7778, 0.6672]);
    let page = |texts: &[(&'static str, Place)], accept| {
        let mut all: Vec<_> = texts.iter().map(|&(t, at)| (t, 0.99, at)).collect();
        all.extend([("取消", 0.99, left), (accept, 0.99, right)]);
        let (frame, mapper, boxes) = read(&paints, &all);
        dialog(&frame, &mapper, &boxes)
    };
    let title = [0.30, 0.31, 0.70, 0.338];
    let (yes, no) = (Some((519, 836)), Some((202, 836)));
    assert_eq!(page(&[("自主训练养成开始确认", title)], "确定"), Some(OfficialPage::StartQuestion { accept: yes, cancel: no }));
    let split = [("要载入这份我的", [0.30, 0.45, 0.70, 0.47]), ("参赛计划吗？", [0.35, 0.48, 0.65, 0.50])];
    assert_eq!(page(&split, "确定"), Some(OfficialPage::RacePlanQuestion { number: None, accept: yes, cancel: no }));
    assert_eq!(page(&split[..1], "确定"), None);
    assert_eq!(page(&[("自主训练养成结果", title)], "确定"), Some(OfficialPage::Finished { confirm: yes }));
    assert_eq!(page(&[("自主训练养成完成", title)], "前往养成"), Some(OfficialPage::Finished { confirm: yes }));
    // The bubble on home, below the button of a dialog that belongs to something else.
    assert_eq!(page(&[("日期已变更", title), ("自主训练养成完成", [0.60, 0.7586, 0.8458, 0.782])], "确定"), None);
    // Another button does not answer for them.
    assert_eq!(page(&[("自主训练养成开始确认", title)], "回复"), Some(OfficialPage::StartQuestion { accept: None, cancel: no }));
    assert_eq!(page(&[("自主训练养成完成", title)], "删除数据"), None);
}

#[test]
fn a_time_counts_as_the_running_page_only_beside_its_label_at_the_bottom() {
    let page = |label, time, y: f64| {
        let (frame, mapper, boxes) = read(&[], &[(label, 0.99, [0.2, y, 0.32, y + 0.02]), (time, 0.99, [0.45, y, 0.65, y + 0.02])]);
        running_page(&frame, &mapper, &boxes)
    };
    assert_eq!(page("剩余时间", "剩余 0:49:12", 0.86), Some(OfficialPage::Running { remaining_secs: 2952 }));
    assert_eq!(page("剩余时间", "剩余 0:49:12", 0.40), None);
    assert_eq!(page("剩余时间", "剩余3天", 0.86), None);
    assert_eq!(page("活动", "剩余 0:49:12", 0.86), None);
}
