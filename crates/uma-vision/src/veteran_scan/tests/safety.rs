use super::*;

const W: u32 = 360;
const H: u32 = 640;

fn text(label: &str, y: f64) -> OcrTextBox {
    ocr(label, [0.12, y, 0.26, y + 0.03], W, H)
}

#[test]
fn capacity_requires_a_unique_management_redirect_without_deletion_cues() {
    let (frame, mapper) = mk(W, H, &[
        ([0.50, 0.62, 0.90, 0.90], [95, 220, 35, 255]),
        ([0.08, 0.62, 0.40, 0.90], [248, 248, 248, 255]),
    ]);
    let action = |s, y| ocr(s, [0.64, y, 0.76, y + 0.04], W, H);
    let observe = |boxes: &[OcrTextBox]| observe_veteran_screen(&frame, &mapper, boxes);
    let notice = text("殿堂优俊少女人数已达上限", 0.35);
    let redirect = action("前往移籍", 0.70);
    for label in ["确定", "移籍", "决定", "OK", "前往移籍", "整理"] {
        for capacity in ["310/310", "已满", "上限"] {
            assert!(observe(&[text("殿堂", 0.04), text(capacity, 0.06), action(label, 0.70)]).is_none());
        }
    }
    for label in ["移籍", "确定", "确认", "决定", "OK"] {
        assert!(observe(&[notice.clone(), action(label, 0.70)]).is_none());
    }
    assert!(observe(&[notice.clone(), redirect.clone(), action("整理", 0.78)]).is_none());
    assert!(observe(&[text("殿堂已满", 0.04), redirect.clone()]).is_none());
    assert!(matches!(observe(&[notice.clone(), redirect.clone()]),
        Some(ObservedVeteranScreen::FullModal { transfer_button: Some(_), .. })));
    for cue in ["取消", "移籍后", "已选", "选定", "1名", "2位", "人数", "无法恢复", "本次移籍1人", "确定移籍"] {
        assert!(observe(&[notice.clone(), redirect.clone(), text(cue, 0.5)]).is_none(), "{cue}");
    }
    let mut cancel = text("取消", 0.81);
    cancel.confidence = 0.70;
    assert!(observe(&[text("殿堂优俊少女一览", 0.03), text("310/310", 0.06),
        action("移籍", 0.81), cancel.clone()]).is_none());
    assert!(observe(&[text("已移籍", 0.36), action("确定", 0.70), cancel]).is_none());
    assert!(matches!(observe(&[text("是否移籍1名？", 0.35), text("310/310", 0.06),
        action("确定", 0.70)]), Some(ObservedVeteranScreen::ConfirmTransfer { batch_count: Some(1), .. })));
}

#[test]
fn factor_counts_and_labels_require_consensus_across_the_whole_cell() {
    let (frame, mapper) = mk(W, H, &[([0.06, 0.19, 0.33, 0.36], [230, 230, 230, 255])]);
    let scan = |labels: &[&str]| {
        let boxes: Vec<_> = labels.iter().map(|s| text(s, 0.25)).collect();
        scan_transfer_rows(&frame, &mapper, &boxes).remove(0)
    };
    for bad in ["0", "03", "1200", "4", "1 3", "1.2", "３", "1x", ""] {
        let row = scan(&[&format!("蓝{bad} 红{bad}")]);
        assert_eq!((row.blue_stars, row.red_stars), (None, None), "{bad}");
    }
    for labels in [
        vec!["蓝1 蓝3", "红3 红1"], vec!["蓝1 红3", "蓝3 红1"], vec!["蓝3 红1", "蓝1 红3"],
        vec!["蓝1 蓝03", "红1 红0"], vec!["蓝1", "蓝", "红", "红1"], vec!["速度1", "英里1"],
    ] {
        let row = scan(&labels);
        assert_eq!((row.blue_stars, row.red_stars), (None, None), "{labels:?}");
    }
    for labels in [
        vec!["蓝速度耐力1", "红英里草地1"], vec!["蓝速度1", "蓝耐力1", "红英里1", "红草地1"],
        vec!["蓝耐力1", "速度", "红草地1", "英里"],
    ] {
        let row = scan(&labels);
        assert_eq!((row.blue_stat, row.red_tag), (None, None), "{labels:?}");
    }
    let mut weak = text("蓝耐力3 红草地3", 0.25);
    weak.confidence = 0.74;
    let row = scan_transfer_rows(&frame, &mapper, &[text("蓝速度1 红英里1", 0.25), weak]).remove(0);
    assert_eq!((row.blue_stars, row.red_stars, row.blue_stat, row.red_tag), (None, None, None, None));
    let row = scan(&["蓝速度1 红英里2", "蓝1速度", "红2英里"]);
    assert_eq!((row.blue_stars, row.red_stars), (Some(1), Some(2)));
    assert_eq!((row.blue_stat, row.red_tag.as_deref()), (Some(0), Some("mile")));
    let row = scan(&["蓝 红3"]);
    assert_eq!((row.blue_stars, row.red_stars), (None, Some(3)));
}

#[test]
fn a_short_grid_requires_a_matching_total_to_prove_exhaustion() {
    let (frame, mapper) = mk(W, H, &[([0.06, 0.19, 0.33, 0.36], [230, 230, 230, 255])]);
    for (total, complete) in [("1/310", true), ("310/310", false), ("?/310", false), ("", false)] {
        let boxes = [text("选择移籍", 0.03), text(total, 0.07), text("蓝3 红1", 0.25), text("已选择0人", 0.9)];
        let Some(ObservedVeteranScreen::TransferSelect { scroll_down, .. }) =
            observe_veteran_screen(&frame, &mapper, &boxes) else { panic!("expected list") };
        assert_eq!(scroll_down.is_none(), complete);
    }
}

#[test]
fn confirmation_and_future_consequences_never_prove_transfer_done() {
    let (frame, mapper) = mk(W, H, &[
        ([0.50, 0.62, 0.90, 0.86], [95, 220, 35, 255]),
        ([0.08, 0.62, 0.40, 0.86], [248, 248, 248, 255]),
    ]);
    let ok = ocr("确定", [0.64, 0.70, 0.76, 0.74], W, H);
    let observe = |boxes: &[OcrTextBox]| observe_veteran_screen(&frame, &mapper, boxes);
    let prompt = [text("确认移籍", 0.30), text("移籍完成后无法撤回", 0.40), text("取消", 0.70), ok.clone()];
    assert!(matches!(observe(&prompt), Some(ObservedVeteranScreen::ConfirmTransfer {
        batch_count: None, cancel_button: Some(_), ..
    })));
    for cue in ["确认移籍", "是否移籍", "移籍确认", "无法撤回", "不可撤回", "取消", "否",
        "后无法恢复", "一旦移籍", "移籍完成后", "之后", "返回", "将会", "是否继续？"] {
        let mut warning = text(cue, 0.45);
        warning.confidence = 0.72;
        assert!(!matches!(observe(&[text("移籍完成", 0.32), warning, ok.clone()]),
            Some(ObservedVeteranScreen::TransferDone { .. })), "{cue}");
    }
    assert!(observe(&[text("移籍完成", 0.32), text("关闭", 0.70), ok.clone()]).is_none());
    assert!(matches!(observe(&[text("移籍完成", 0.32), ok]),
        Some(ObservedVeteranScreen::TransferDone { .. })));
}

#[test]
fn each_factor_rating_and_label_ends_at_the_next_color() {
    let (frame, mapper) = mk(W, H, &[([0.06, 0.19, 0.33, 0.36], [230, 230, 230, 255])]);
    let scan = |label| scan_transfer_rows(&frame, &mapper, &[text(label, 0.25)]).remove(0);
    for (label, blue, red) in [
        ("蓝速度 红英里2", None, Some(2)), ("红英里 蓝速度2", Some(2), None),
        ("蓝速度 绿耐力2 红英里 白草地3", None, None),
        ("红英里 白草地2 蓝速度 绿耐力3", None, None),
        ("蓝速度1 绿耐力3 红英里2 白草地1", Some(1), Some(2)),
    ] {
        let row = scan(label);
        assert_eq!((row.blue_stars, row.red_stars), (blue, red), "{label}");
        assert_eq!((row.blue_stat, row.red_tag.as_deref()), (Some(0), Some("mile")), "{label}");
    }
    let row = scan("蓝1 绿速度2 红2 白英里3");
    assert_eq!((row.blue_stat, row.red_tag), (None, None));
}

#[test]
fn the_client_notice_of_a_full_hall_is_known_whatever_its_buttons() {
    let (frame, mapper) = mk(W, H, &[]);
    let lines = [text("名人堂优俊少女已达上限", 0.36), text("开始养成需要先转队名人堂优俊少女", 0.42)];
    let full = |boxes: &[OcrTextBox]| matches!(observe_veteran_screen(&frame, &mapper, boxes),
        Some(ObservedVeteranScreen::FullModal { transfer_button: None, close_button: None }));
    assert!(full(&lines));
    let mut page = lines.to_vec();
    page.extend([text("名人堂优俊少女上限", 0.30), text("取消", 0.66), text("前往", 0.66)]);
    assert!(full(&page));
    for other in [&lines[..1], &lines[1..], &[text("名人堂优俊少女一览", 0.04), text("是否让该优俊少女转队？", 0.40)]] {
        assert!(!full(other), "{other:?}");
    }
}
