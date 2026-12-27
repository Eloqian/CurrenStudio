//! Synthetic panels exercise both the public detector and the scene/control binding path.
use uma_core::{Frame, PixelFormat, StageRect, ViewportMapper};
use uma_vision::structural_screen::{
    classify_modal_ocr, classify_structural_modal_ocr, has_protected_modal_text, is_postrun_veteran_details,
};
use uma_vision::universal_modal::{
    AUTH_HOLD_TAG, CONFLICT_HOLD_TAG, DATE_CHANGE_TAG, LIMITED_SHOP_TAG, REWARD_ADVANCE_TAG, factor_confirm_identity,
    is_borrow_confirm_modal, is_career_mode_select, is_date_change_notice, is_limited_shop_notice,
    is_takeover_or_auth_modal,
};
use uma_vision::{OcrTextBox, RerollCost, UniversalScreenHit as Hit, classify_universal_screen};

const GREEN: [u8; 4] = [100, 220, 30, 255];
const WHITE: [u8; 4] = [250, 250, 250, 255];

fn panel(left: Option<[u8; 4]>, right: [u8; 4]) -> (Frame, ViewportMapper) {
    let (w, h) = (180, 320);
    let mut pixels = [55, 55, 55, 255].repeat(w * h);
    for (x, color) in [(16, left), (100, Some(right))] {
        if let Some(color) = color {
            for y in 194..218 {
                for col in x..x + 64 {
                    let offset = 4 * (y * w + col);
                    pixels[offset..offset + 4].copy_from_slice(&color);
                }
            }
        }
    }
    let mapper = ViewportMapper::from_size(w as u32, h as u32).unwrap();
    let frame = Frame {
        frame_id: 1,
        width: w as u32,
        height: h as u32,
        captured_at_ms: 0,
        format: PixelFormat::Rgba8,
        bytes: pixels.into(),
    };
    (frame, mapper)
}

fn label(text: &str, x: u32, y: u32) -> OcrTextBox {
    OcrTextBox {
        text: text.into(),
        confidence: 0.99,
        rect_px: StageRect { x: x - 12, y: y - 5, width: 24, height: 10 },
    }
}

fn right(text: &str) -> OcrTextBox {
    label(text, 132, 206)
}
fn left(text: &str) -> OcrTextBox {
    label(text, 48, 206)
}
fn title(text: &str) -> OcrTextBox {
    label(text, 90, 86)
}

fn blocked(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) {
    for classify in [classify_universal_screen, classify_structural_modal_ocr, classify_modal_ocr] {
        assert_eq!(classify(frame, mapper, boxes), None, "{boxes:?}");
    }
}

#[test]
fn destructive_text_blocks_generic_settlement_and_notice_fallbacks() {
    let (f, m) = panel(None, GREEN);
    for verb in ["放弃", "删除", "重置", "解散", "解除", "覆盖", "注销", "放 弃"] {
        let mut warning = title(verb);
        warning.confidence = 0.73;
        let boxes = [warning, right("确定"), title("今后不再提示"), title("获得奖励")];
        assert!(has_protected_modal_text(&boxes));
        blocked(&f, &m, &boxes[..2]);
        blocked(&f, &m, &boxes);
    }
    for question in ["是否放弃养成", "是否继续", "确认", "继续吗"] {
        blocked(&f, &m, &[title(question), right("确定")]);
    }
    let (f, m) = panel(Some(WHITE), GREEN);
    let mut cancel = left("取消");
    for confidence in [0.99, 0.84] {
        cancel.confidence = confidence;
        blocked(&f, &m, &[title("是否放弃养成"), right("确定"), cancel.clone()]);
    }
    assert!(matches!(
        classify_modal_ocr(&f, &m, &[title("继续养成"), left("取消"), right("继续")]),
        Some(Hit::SafeAdvance { tag: 8, .. })
    ));
}

#[test]
fn visual_cancel_veto_survives_missing_or_misread_text() {
    let (f, m) = panel(Some(WHITE), GREEN);
    blocked(&f, &m, &[right("确定")]);
    let mut uncertain = left("取");
    uncertain.confidence = 0.67;
    blocked(&f, &m, &[right("确定"), uncertain]);
    let (f, m) = panel(None, GREEN);
    assert_eq!(classify_modal_ocr(&f, &m, &[right("确定")]), Some(Hit::SafeAdvance { tap: (132, 206), tag: 10 }));
}

#[test]
fn white_cancel_outline_on_a_light_panel_still_vetoes_the_action() {
    let (mut f, m) = panel(None, GREEN);
    let pixels = std::sync::Arc::make_mut(&mut f.bytes);
    for y in 170..235 {
        for x in 0..98 {
            let offset = 4 * (y * 180 + x);
            let outline = matches!(y, 194 | 217) && (16..80).contains(&x);
            let ink = (42..55).contains(&x) && (203..210).contains(&y);
            let color = if outline || ink { [55, 55, 55, 255] } else { WHITE };
            pixels[offset..offset + 4].copy_from_slice(&color);
        }
    }
    blocked(&f, &m, &[right("确定")]);
    blocked(&f, &m, &[title("获得奖励"), label("宝石×5", 90, 145), right("下一步")]);
}

#[test]
fn prep_owns_borrow_and_event_tier_even_with_overlapping_notices() {
    for white in [None, Some(WHITE)] {
        let (f, m) = panel(white, GREEN);
        for prompt in ["借用确认", "租借确认", "选择养成模式"] {
            let mut boxes = vec![title(prompt), right("确定")];
            if white.is_some() {
                boxes.push(left("取消"));
            }
            assert_eq!(is_borrow_confirm_modal(&boxes), prompt != "选择养成模式");
            assert_eq!(is_career_mode_select(&boxes), prompt == "选择养成模式");
            assert!(has_protected_modal_text(&boxes));
            blocked(&f, &m, &boxes);
            boxes.push(label("今日借用次数", 90, 123));
            boxes.push(label("今后不再提示", 90, 160));
            blocked(&f, &m, &boxes);
        }
    }
}

#[test]
fn network_and_maintenance_precede_loading_without_inventing_a_retry() {
    let (f, m) = panel(Some(WHITE), GREEN);
    for classify in [classify_universal_screen, classify_structural_modal_ocr, classify_modal_ocr] {
        for error in ["连接中断", "连接已断开", "通信错误", "通信中断", "网络错误"] {
            let boxes = [title(error), label("连接中...", 90, 36), right("重试")];
            assert_eq!(classify(&f, &m, &boxes), Some(Hit::ConnectionError { tap: (132, 206), tag: 6 }));
            assert_eq!(classify(&f, &m, &boxes[..2]), None);
            assert_eq!(
                classify(&f, &m, &[title(error), left("返回标题"), right("重试")]),
                Some(Hit::ConnectionError { tap: (132, 206), tag: 6 })
            );
            assert_eq!(
                classify(&f, &m, &[title(error), left("返回标题")]),
                Some(Hit::ConnectionError { tap: (48, 206), tag: 7 })
            );
        }
        assert_eq!(
            classify(&f, &m, &[title("连接中断"), title("服务器维护中"), title("下载中")]),
            Some(Hit::Maintenance { tag: 27 })
        );
        for marker in ["连接中", "连接中…", "通信中", "下载中", "Loading"] {
            let boxes = [title(marker), title("追加数据下载"), right("确定")];
            assert_eq!(classify(&f, &m, &boxes), Some(Hit::Loading));
        }
    }
}

#[test]
fn takeover_is_passive_even_when_retry_or_title_is_visible() {
    let (f, m) = panel(Some(WHITE), GREEN);
    for cue in ["其他设备", "异地登录", "另一台设备", "别处登录", "重复登录", "其他终端"]
    {
        let mut boxes = [title(cue), right("重试"), title("连接中断"), left("返回标题")];
        for len in 1..=boxes.len() {
            assert!(is_takeover_or_auth_modal(&boxes[..len]));
            let hold = Some(Hit::Maintenance { tag: AUTH_HOLD_TAG });
            assert_eq!(classify_universal_screen(&f, &m, &boxes[..len]), hold);
            assert_eq!(classify_modal_ocr(&f, &m, &boxes[..len]), hold);
        }
        boxes[0].confidence = 0.89;
        assert!(!is_takeover_or_auth_modal(&boxes));
    }
    assert!(!is_takeover_or_auth_modal(&[title("连接中断"), title("维护中")]));
    // Two dialogs share this title. Without a text it is neither, and nothing on it is tapped.
    let boxes = [title("连接冲突"), right("重试"), title("连接中断"), left("返回标题")];
    for len in 1..=boxes.len() {
        assert!(!is_takeover_or_auth_modal(&boxes[..len]) && has_protected_modal_text(&boxes[..len]));
        let hold = Some(Hit::Maintenance { tag: CONFLICT_HOLD_TAG });
        assert_eq!(classify_universal_screen(&f, &m, &boxes[..len]), hold);
        assert_eq!(classify_modal_ocr(&f, &m, &boxes[..len]), hold);
    }
}

#[test]
fn reward_exception_requires_an_explicit_title_and_a_single_next_button() {
    let (f, m) = panel(None, GREEN);
    for summary in ["获得粉丝", "亲密度"] {
        assert!(matches!(
            classify_modal_ocr(&f, &m, &[title(summary), right("下一步")]),
            Some(Hit::SafeAdvance { tag: 14, .. })
        ));
    }
    for item in ["宝石×5", "胡萝卜", "金币", "马尼", "玛尼", "训练值", "TP", "技能点数", "闹钟", "能量饮料"]
    {
        let boxes = [title("获得奖励"), label(item, 90, 144), right("下一步")];
        assert!(has_protected_modal_text(&boxes), "{item}");
        assert_eq!(
            classify_modal_ocr(&f, &m, &boxes),
            Some(Hit::SafeAdvance { tap: (132, 206), tag: REWARD_ADVANCE_TAG }),
            "{item}"
        );
        blocked(&f, &m, &boxes[1..]);
        for other in ["确定", "继续", "下一页"] {
            blocked(&f, &m, &[boxes[0].clone(), boxes[1].clone(), right(other)]);
        }
    }
    for caption in [title("即将获得奖励"), label("获得奖励", 90, 150), title("获得粉丝")] {
        blocked(&f, &m, &[caption, label("宝石×5", 90, 129), right("下一步")]);
    }
    let mut boxes = vec![title("获得奖励"), label("宝石×5", 90, 141), right("下一步")];
    for color in [WHITE, GREEN] {
        let (f, m) = panel(Some(color), GREEN);
        if color == WHITE {
            blocked(&f, &m, &boxes);
        } else {
            for action in ["下一步", "确定", "前往"] {
                boxes.push(left(action));
                blocked(&f, &m, &boxes);
                boxes.pop();
            }
        }
    }
}

#[test]
fn weak_debit_choice_or_destructive_text_anywhere_blocks_currency_rewards() {
    let (f, m) = panel(None, GREEN);
    for word in [
        "消耗",
        "花 费",
        "支付",
        "扣除",
        "购买",
        "需要",
        "确认",
        "是否",
        "移籍",
        "重随",
        "取消",
        "否",
        "限时特卖",
        "放弃",
        "选择",
        "使用",
        "兑换",
        "单价",
        "确定因子",
        "重新挑战",
    ] {
        let mut veto = label(word, 90, 306);
        veto.confidence = 0.55;
        blocked(&f, &m, &[title("获得奖励"), label("宝石×5", 90, 141), right("下一步"), veto]);
    }
}

#[test]
fn factor_prices_use_only_rows_from_the_dialog_header_to_the_controls() {
    let (f, m) = panel(Some(WHITE), GREEN);
    let mut boxes = vec![title("重新获得因子"), left("取消"), right("确定")];
    for (x, y) in [(90, 15), (90, 68), (14, 132), (166, 132), (90, 205), (90, 291)] {
        boxes.push(label("免费重随", x, y));
        assert!(matches!(classify_modal_ocr(&f, &m, &boxes), Some(Hit::FactorConfirmReroll { cost: RerollCost::Unread, .. })));
        boxes.pop();
    }
    boxes.extend([label("免费重随", 90, 136), label("消耗30TP", 90, 15)]);
    assert!(matches!(classify_modal_ocr(&f, &m, &boxes), Some(Hit::FactorConfirmReroll { cost: RerollCost::Tp(0), .. })));
    boxes[3] = label("消耗30TP", 90, 136);
    boxes[4] = label("消耗60TP", 90, 250);
    assert!(matches!(classify_modal_ocr(&f, &m, &boxes), Some(Hit::FactorConfirmReroll { cost: RerollCost::Tp(30), .. })));
    boxes[4].rect_px.y = 158;
    boxes[4].confidence = 0.76;
    // Two prices: the higher one counts.
    assert!(matches!(classify_modal_ocr(&f, &m, &boxes), Some(Hit::FactorConfirmReroll { cost: RerollCost::Tp(60), .. })));
    assert!(factor_confirm_identity(&f, &m, &boxes).is_none());
}

#[test]
fn competing_factor_instructions_do_not_authorize_a_free_reroll_or_accept() {
    let (f, m) = panel(Some(WHITE), GREEN);
    let boxes = [
        title("消耗30TP重新获得因子"),
        label("重新获得因子", 90, 117),
        label("免费重随", 90, 136),
        left("取消"),
        right("确定"),
    ];
    assert!(matches!(classify_modal_ocr(&f, &m, &boxes), Some(Hit::FactorConfirmReroll { cost: RerollCost::Tp(30), .. })));
    for (heading, question) in
        [("选择因子", "是否消耗30TP重新获得因子？"), ("确定因子", "是否重随？"), ("重新获得因子", "是否免费选择因子？")]
    {
        let boxes = [title(heading), label(question, 90, 117), left("取消"), right("确定")];
        blocked(&f, &m, &boxes);
        assert!(factor_confirm_identity(&f, &m, &boxes).is_none());
    }
}

#[test]
fn factor_identity_keeps_competing_cues_without_fabricating_a_winner() {
    let (f, m) = panel(Some(WHITE), GREEN);
    let mut boxes = vec![
        title("选择因子"),
        label("是否确认选择当前因子？", 90, 117),
        left("取消"),
        right("确定因子"),
        label("速度★★", 90, 24),
        label("重新获得因子", 90, 288),
    ];
    assert!(matches!(classify_modal_ocr(&f, &m, &boxes), Some(Hit::FactorConfirmAccept { .. })));
    assert!(factor_confirm_identity(&f, &m, &boxes).unwrap().is_empty());
    boxes.extend([label("速度★★★", 90, 134), label("英里", 90, 150), label("第2个", 90, 165), label("耐力", 90, 180)]);
    let cues = factor_confirm_identity(&f, &m, &boxes).unwrap();
    assert_eq!(cues.len(), 4);
    assert_eq!(cues[0].blue_stat, Some(0));
    assert_eq!(cues[1].red_tag, Some("mile"));
    assert_eq!(cues[2].text, "第2个");
    assert_eq!(cues[3].blue_stat, Some(1));
    boxes[0] = title("确认选择");
    boxes[1] = label("是否继续", 90, 117);
    assert!(factor_confirm_identity(&f, &m, &boxes).is_none());
}

#[test]
fn retained_details_share_the_white_close_and_no_green_action_rule() {
    let (mut f, m) = panel(None, GREEN);
    let pixels = std::sync::Arc::make_mut(&mut f.bytes);
    for y in 280..312 {
        for x in 55..125 {
            let offset = 4 * (y * 180 + x);
            pixels[offset..offset + 4].copy_from_slice(&WHITE);
        }
    }
    for tab in ["技能", "因子"] {
        let boxes = [title("养成信息"), label(tab, 90, 141), label("关闭", 90, 295), right("继续")];
        assert!(is_postrun_veteran_details(&f, &m, &boxes[..3]));
        assert_eq!(classify_modal_ocr(&f, &m, &boxes[..3]), Some(Hit::SafeDismiss { tap: (90, 295), tag: 21 }));
        assert!(!is_postrun_veteran_details(&f, &m, &boxes[..2]));
        assert!(!is_postrun_veteran_details(&f, &m, &boxes));
    }
}

#[test]
fn daily_notices_expose_ownership_without_changing_legacy_tags() {
    let (f, m) = panel(Some(WHITE), GREEN);
    for text in ["日期变更", "日期变化"] {
        let boxes = [title(text), right("确定")];
        assert!(is_date_change_notice(&boxes[..1]));
        assert!(!is_limited_shop_notice(&boxes));
        assert!(matches!(classify_modal_ocr(&f, &m, &boxes), Some(Hit::SafeDismiss { tag: DATE_CHANGE_TAG, .. })));
    }
    let boxes = [title("限时特卖开放"), left("关闭")];
    assert!(is_limited_shop_notice(&boxes[..1]));
    assert!(!is_date_change_notice(&boxes));
    assert!(matches!(classify_modal_ocr(&f, &m, &boxes), Some(Hit::SafeDismiss { tag: LIMITED_SHOP_TAG, .. })));
}

#[test]
fn low_confidence_bare_question_icon_noise_does_not_veto_but_confident_or_compound_still_does() {
    let mut noise = label("?", 60, 220);
    noise.confidence = 0.46;
    assert!(!has_protected_modal_text(&[noise]));
    for (text, conf) in [("?", 0.62), ("?", 0.75), ("？", 0.40), ("购买?", 0.40), ("合计?SP", 0.40), ("是否", 0.40)] {
        let mut bx = label(text, 60, 220);
        bx.confidence = conf;
        assert!(has_protected_modal_text(&[bx]), "{text}@{conf}");
    }
}
