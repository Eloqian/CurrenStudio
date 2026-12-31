use super::*;
use std::sync::Arc;
use uma_core::PixelFormat;

fn mk_frame(w: u32, h: u32, paints: &[([f64; 4], [u8; 4])]) -> (Frame, ViewportMapper) {
    let mut bytes = vec![235u8; (w * h * 4) as usize];
    for (n, rgba) in paints {
        let (x0, y0) = ((n[0] * f64::from(w)) as u32, (n[1] * f64::from(h)) as u32);
        let (x1, y1) = ((n[2] * f64::from(w)) as u32, (n[3] * f64::from(h)) as u32);
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y * w + x) * 4) as usize;
                bytes[i..i + 4].copy_from_slice(rgba);
            }
        }
    }
    (
        Frame { frame_id: 1, width: w, height: h, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: Arc::from(bytes) },
        ViewportMapper::from_size(w, h).unwrap(),
    )
}

fn b(text: &str, conf: f32, n: [f64; 4], w: u32, h: u32) -> OcrTextBox {
    let (x0, y0) = ((n[0] * f64::from(w)) as u32, (n[1] * f64::from(h)) as u32);
    let (x1, y1) = ((n[2] * f64::from(w)) as u32, (n[3] * f64::from(h)) as u32);
    OcrTextBox { text: text.into(), confidence: conf, rect_px: StageRect { x: x0, y: y0, width: (x1 - x0).max(2), height: (y1 - y0).max(2) } }
}

#[test]
fn loading_blocks_and_two_button_guards_handle_home_reroll_and_carrots() {
    let (w, h) = (720, 1280);
    let (f, m) = mk_frame(w, h, &[
        ([0.08, 0.89, 0.48, 0.95], [250, 250, 250, 255]),
        ([0.52, 0.89, 0.92, 0.95], [100, 220, 30, 255]),
    ]);
    assert_eq!(classify_universal_screen(&f, &m, &[b("连接中...", 0.95, [0.4, 0.5, 0.6, 0.53], w, h)]), Some(UniversalScreenHit::Loading));

    let finished = vec![
        b("完成养成", 0.99, [0.35, 0.10, 0.65, 0.14], w, h),
        b("返回首页", 0.99, [0.22, 0.90, 0.36, 0.93], w, h),
        b("再次养成", 0.99, [0.64, 0.90, 0.78, 0.93], w, h),
    ];
    assert!(matches!(classify_universal_screen(&f, &m, &finished), Some(UniversalScreenHit::ReturnHome { tag: 1, tap: (x, _) }) if x < 360));

    let finished_alt = vec![
        b("完成养成", 0.99, [0.35, 0.10, 0.65, 0.14], w, h),
        b("返回主页", 0.99, [0.22, 0.90, 0.36, 0.93], w, h),
        b("再次养成", 0.99, [0.64, 0.90, 0.78, 0.93], w, h),
    ];
    assert!(matches!(classify_universal_screen(&f, &m, &finished_alt), Some(UniversalScreenHit::ReturnHome { tag: 1, tap: (x, _) }) if x < 360));
    let finished_go = vec![
        b("完成养成", 0.99, [0.40, 0.31, 0.60, 0.34], w, h),
        b("前往主页", 0.99, [0.20, 0.90, 0.36, 0.93], w, h),
        b("团队编成", 0.99, [0.64, 0.90, 0.80, 0.93], w, h),
    ];
    assert!(matches!(classify_universal_screen(&f, &m, &finished_go), Some(UniversalScreenHit::ReturnHome { tag: 1, tap: (x, _) }) if x < 360));
    assert_eq!(classify_universal_screen(&f, &m, &[b("训练值不足", 0.99, [0.35, 0.3, 0.65, 0.34], w, h), b("是否回复", 0.99, [0.35, 0.45, 0.65, 0.49], w, h)]), Some(UniversalScreenHit::StaminaModal { tag: 1 }));
    assert_eq!(classify_universal_screen(&f, &m, &[b("确认", 0.99, [0.40, 0.28, 0.60, 0.31], w, h), b("养成所需", 0.99, [0.20, 0.44, 0.40, 0.48], w, h), b("训练值", 0.99, [0.42, 0.44, 0.56, 0.48], w, h), b("还差 11", 0.99, [0.58, 0.44, 0.76, 0.48], w, h), b("是否进行回复？", 0.99, [0.30, 0.50, 0.70, 0.54], w, h), b("否", 0.99, [0.24, 0.90, 0.32, 0.93], w, h), b("回复", 0.99, [0.68, 0.90, 0.78, 0.93], w, h)]), Some(UniversalScreenHit::StaminaModal { tag: 1 }));
    assert_eq!(classify_universal_screen(&f, &m, &[b("确认", 1.0, [0.45, 0.31, 0.55, 0.34], w, h), b("还需4训练值才可开始养成", 0.99, [0.30, 0.47, 0.70, 0.49], w, h), b("是否回复训练值？", 0.99, [0.36, 0.52, 0.63, 0.54], w, h), b("否", 0.99, [0.26, 0.64, 0.30, 0.67], w, h), b("回复", 1.0, [0.67, 0.64, 0.78, 0.67], w, h)]), Some(UniversalScreenHit::StaminaModal { tag: 1 }));
    assert_eq!(classify_universal_screen(&f, &m, &[b("回复训练值", 0.99, [0.35, 0.3, 0.65, 0.34], w, h), b("回复饮料", 0.99, [0.2, 0.5, 0.4, 0.54], w, h)]), Some(UniversalScreenHit::StaminaModal { tag: 2 }));
    assert_eq!(classify_universal_screen(&f, &m, &[b("回复训练值", 0.99, [0.39, 0.04, 0.61, 0.07], w, h), b("宝石", 0.99, [0.21, 0.11, 0.28, 0.13], w, h), b("能量饮料30", 0.99, [0.21, 0.21, 0.40, 0.24], w, h)]), Some(UniversalScreenHit::StaminaModal { tag: 2 }));
    assert_eq!(classify_universal_screen(&f, &m, &[b("使用确认", 0.99, [0.35, 0.3, 0.65, 0.34], w, h), b("体力药", 0.99, [0.2, 0.5, 0.4, 0.54], w, h)]), Some(UniversalScreenHit::StaminaModal { tag: 3 }));
    assert_ne!(classify_universal_screen(&f, &m, &[b("使用确认", 0.99, [0.35, 0.3, 0.65, 0.34], w, h), b("体力药", 0.99, [0.2, 0.5, 0.4, 0.54], w, h), b("胡萝卜", 0.99, [0.2, 0.56, 0.4, 0.60], w, h)]), Some(UniversalScreenHit::StaminaModal { tag: 3 }));
    assert_eq!(classify_universal_screen(&f, &m, &[b("使用确认", 0.99, [0.35, 0.3, 0.65, 0.34], w, h), b("胡萝卜", 0.99, [0.2, 0.56, 0.4, 0.60], w, h)]), Some(UniversalScreenHit::StaminaModal { tag: 4 }));
    assert_eq!(classify_universal_screen(&f, &m, &[b("服务器维护中，请稍后再试", 0.99, [0.2, 0.4, 0.8, 0.46], w, h)]), Some(UniversalScreenHit::Maintenance { tag: 27 }));

    let (f_mid, m_mid) = mk_frame(w, h, &[
        ([0.08, 0.63, 0.48, 0.69], [250, 250, 250, 255]),
        ([0.52, 0.63, 0.92, 0.69], [100, 220, 30, 255]),
    ]);
    for (tag, boxes_in) in [
        (8u16, vec![b("继续养成", 0.99, [0.35, 0.31, 0.65, 0.34], w, h), b("取消", 0.99, [0.22, 0.64, 0.34, 0.67], w, h), b("继续", 0.99, [0.64, 0.64, 0.78, 0.67], w, h)]),
        (9, vec![b("事件缩短设定", 0.99, [0.35, 0.31, 0.65, 0.34], w, h), b("确定", 0.99, [0.64, 0.64, 0.78, 0.67], w, h)]),
        (12, vec![b("合宿休息", 0.99, [0.35, 0.31, 0.65, 0.34], w, h), b("是否休息？", 0.99, [0.25, 0.45, 0.75, 0.48], w, h), b("取消", 0.99, [0.22, 0.64, 0.34, 0.67], w, h), b("确定", 0.99, [0.64, 0.64, 0.78, 0.67], w, h)]),
        (GOAL_FANS_TAG, vec![b("粉丝数未达到目标赛事要求", 0.99, [0.24, 0.25, 0.77, 0.27], w, h), b("取消", 0.99, [0.22, 0.64, 0.34, 0.67], w, h), b("前往赛事", 0.99, [0.64, 0.64, 0.80, 0.67], w, h)]),
        (GOAL_FANS_TAG, vec![b("目标粉丝数不足", 0.99, [0.24, 0.25, 0.77, 0.27], w, h), b("取消", 0.99, [0.22, 0.64, 0.34, 0.67], w, h), b("前往赛事", 0.99, [0.64, 0.64, 0.80, 0.67], w, h)]),
    ] {
        assert!(matches!(classify_universal_screen(&f_mid, &m_mid, &boxes_in), Some(UniversalScreenHit::SafeAdvance { tag: t, .. }) if t == tag));
    }
    assert!(matches!(classify_universal_screen(&f_mid, &m_mid, &[b("通信错误", 0.99, [0.35, 0.35, 0.65, 0.39], w, h), b("重试", 0.99, [0.64, 0.64, 0.78, 0.67], w, h)]), Some(UniversalScreenHit::ConnectionError { tag: 6, .. })));
    let (f_conn, m_conn) = mk_frame(w, h, &[([0.30, 0.62, 0.70, 0.68], [250, 250, 250, 255])]);
    assert!(matches!(classify_universal_screen(&f_conn, &m_conn, &[b("连接冲突错误", 0.99, [0.36, 0.29, 0.64, 0.34], w, h), b("已在其他设备登录，即将返回标题界面", 0.99, [0.22, 0.48, 0.78, 0.52], w, h), b("返回标题页面", 0.99, [0.37, 0.63, 0.63, 0.67], w, h)]), Some(UniversalScreenHit::Maintenance { tag: AUTH_HOLD_TAG })));
    let reward = |item, y0: f64| {
        let boxes = [b("获得了", 0.99, [0.446, 0.673, 0.549, 0.696], w, h), b(item, 0.99, [0.43, y0, 0.565, y0 + 0.025], w, h)];
        helpers::login_reward_line(&f, &boxes).is_some()
    };
    // 25 Dec: the question mark of the card's name was taken for a question.
    let (gift, at) = mk_frame(w, h, &[([0.875, 0.940, 0.935, 0.968], [249, 249, 249, 255]), ([0.875, 0.940, 0.897, 0.968], [140, 80, 32, 255])]);
    let received = |last| [("获得了", [0.446, 0.529, 0.55, 0.552]), ("[Balliamo?]贵妇人", [0.342, 0.556, 0.658, 0.58]), ("宝石", [0.461, 0.584, 0.536, 0.606]), last]
        .map(|(text, place)| b(text, 0.99, place, w, h));
    assert!(matches!(classify_universal_screen(&gift, &at, &received(("x300", [0.6, 0.457, 0.725, 0.484]))),
        Some(UniversalScreenHit::SafeDismiss { tag: LOGIN_RECEIPT_TAG, .. })));
    assert_eq!(classify_universal_screen(&gift, &at, &received(("是否领取？", [0.36, 0.75, 0.64, 0.78]))), None);
    assert!(reward("宝石", 0.70) && reward("协助积分", 0.70) && !reward("协助积分", 0.79));
    let sale = vec![b("限时特卖开放", 0.99, [0.35, 0.31, 0.65, 0.34], w, h), b("关闭", 0.99, [0.22, 0.64, 0.34, 0.67], w, h)];
    assert!(matches!(classify_universal_screen(&f_mid, &m_mid, &sale), Some(UniversalScreenHit::SafeDismiss { tag: 13, .. })));

    let reroll_tp = vec![
        b("重新获得因子", 0.99, [0.35, 0.25, 0.65, 0.28], w, h),
        b("是否消耗通行证重新获得？", 0.99, [0.25, 0.50, 0.75, 0.54], w, h),
        b("取消", 0.99, [0.22, 0.90, 0.34, 0.93], w, h),
        b("重新获得", 0.99, [0.64, 0.90, 0.78, 0.93], w, h),
    ];
    let cost = |f: &Frame, m: &ViewportMapper, boxes: &[OcrTextBox]| match classify_universal_screen(f, m, boxes) {
        Some(UniversalScreenHit::FactorConfirmReroll { cost, .. }) => Some(cost),
        other => { assert_eq!(other, None); None }
    };
    assert_eq!(cost(&f, &m, &reroll_tp), Some(RerollCost::Unread));

    let reroll_mid = vec![
        b("重新获得因子确认", 0.99, [0.35, 0.31, 0.65, 0.34], w, h),
        b("是否确认执行？", 0.99, [0.25, 0.45, 0.75, 0.48], w, h),
        b("取消", 0.99, [0.22, 0.64, 0.34, 0.67], w, h),
        b("重新获得因子", 0.99, [0.58, 0.64, 0.86, 0.67], w, h),
    ];
    // The real question names no price, only the TP before and after.
    assert_eq!(cost(&f_mid, &m_mid, &reroll_mid), Some(RerollCost::Unread));
    let finalize_mid = vec![
        b("选择因子", 0.99, [0.35, 0.31, 0.65, 0.34], w, h),
        b("是否确认选择当前因子？", 0.99, [0.25, 0.45, 0.75, 0.48], w, h),
        b("取消", 0.99, [0.22, 0.64, 0.34, 0.67], w, h),
        b("确定因子", 0.99, [0.60, 0.64, 0.84, 0.67], w, h),
    ];
    assert!(matches!(classify_universal_screen(&f_mid, &m_mid, &finalize_mid), Some(UniversalScreenHit::FactorConfirmAccept { tag: 4, .. })));

    let mut reroll_carrot = reroll_tp;
    reroll_carrot[1] = b("是否消耗胡萝卜30个重新获得？", 0.99, [0.25, 0.50, 0.75, 0.54], w, h);
    assert_eq!(cost(&f, &m, &reroll_carrot), Some(RerollCost::NotTp));

    let derail = vec![
        b("前往活动首页查看详情？", 0.99, [0.25, 0.50, 0.75, 0.54], w, h),
        b("取消", 0.99, [0.22, 0.90, 0.34, 0.93], w, h),
        b("确定", 0.99, [0.64, 0.90, 0.78, 0.93], w, h),
    ];
    assert!(matches!(classify_universal_screen(&f, &m, &derail), Some(UniversalScreenHit::SafeDismiss { tag: 2, .. })));
}

#[test]
fn generic_advance_and_close_reject_active_screens_and_unrecognized_two_button_dialogs() {
    let (w, h) = (720, 1280);
    let (f_adv, m) = mk_frame(w, h, &[([0.30, 0.89, 0.70, 0.95], [100, 220, 30, 255])]);
    assert!(matches!(
        classify_universal_screen(&f_adv, &m, &[b("称号获取", 0.99, [0.4, 0.04, 0.6, 0.07], w, h), b("在G1赛事及训练中胜出", 0.99, [0.2, 0.4, 0.8, 0.45], w, h), b("下一页", 0.99, [0.44, 0.90, 0.56, 0.93], w, h)]),
        Some(UniversalScreenHit::SafeAdvance { tag: 14, .. })
    ));
    assert!(matches!(
        classify_universal_screen(&f_adv, &m, &[b("获得奖励", 0.99, [0.26, 0.02, 0.74, 0.08], w, h), b("获得的活动积分", 0.99, [0.09, 0.47, 0.32, 0.49], w, h), b("干劲满溢甜点", 0.99, [0.23, 0.71, 0.39, 0.73], w, h), b("下一页", 0.99, [0.44, 0.91, 0.56, 0.94], w, h)]),
        Some(UniversalScreenHit::SafeAdvance { tag: 14, .. })
    ));
    assert_eq!(
        classify_universal_screen(&f_adv, &m, &[b("取消", 0.99, [0.22, 0.90, 0.34, 0.93], w, h), b("确定", 0.99, [0.44, 0.90, 0.56, 0.93], w, h)]),
        None
    );
    assert_eq!(
        classify_universal_screen(&f_adv, &m, &[b("训练", 0.99, [0.2, 0.2, 0.4, 0.24], w, h), b("确定", 0.99, [0.44, 0.90, 0.56, 0.93], w, h)]),
        None
    );

    let (f_adv_mid, m_adv_mid) = mk_frame(w, h, &[([0.30, 0.62, 0.70, 0.68], [100, 220, 30, 255])]);
    let mid = |heading| classify_universal_screen(&f_adv_mid, &m_adv_mid, &[
        b(heading, 0.99, [0.4, 0.3, 0.6, 0.34], w, h),
        b("继续", 0.99, [0.44, 0.64, 0.56, 0.67], w, h),
    ]);
    assert_eq!(mid("选择因子"), None);
    assert!(matches!(mid("提示"), Some(UniversalScreenHit::SafeAdvance { tag: 10, .. })));

    let (f_close, m2) = mk_frame(w, h, &[([0.30, 0.62, 0.70, 0.68], [250, 250, 250, 255])]);
    assert!(matches!(
        classify_universal_screen(&f_close, &m2, &[b("亲密度奖励", 0.99, [0.4, 0.3, 0.6, 0.34], w, h), b("关闭", 0.99, [0.44, 0.64, 0.56, 0.67], w, h)]),
        Some(UniversalScreenHit::SafeClose { tag: 20, .. })
    ));
    let (f_notice, m_notice) = mk_frame(w, h, &[([0.03, 0.025, 0.97, 0.072], [100, 220, 30, 255]), ([0.30, 0.89, 0.70, 0.96], [250, 250, 250, 255]), ([0.55, 0.89, 0.88, 0.95], [100, 220, 30, 255])]);
    assert!(matches!(classify_universal_screen(&f_notice, &m_notice, &[b("公告", 0.99, [0.45, 0.037, 0.55, 0.067], w, h), b("关闭", 0.99, [0.44, 0.91, 0.56, 0.94], w, h)]), Some(UniversalScreenHit::SafeDismiss { tag: NEWS_TAG, .. })));
    assert_eq!(classify_universal_screen(&f_notice, &m_notice, &[b("公告", 0.99, [0.45, 0.037, 0.55, 0.067], w, h), b("关闭", 0.99, [0.22, 0.91, 0.34, 0.94], w, h), b("前往", 0.99, [0.64, 0.91, 0.78, 0.94], w, h)]), None);
}

#[test]
fn cn_career_complete_team_edit_modal_returns_home_via_left_white_close() {
    let (w, h) = (720, 1280);
    let (f_mid, m_mid) = mk_frame(
        w,
        h,
        &[
            ([0.08, 0.625, 0.48, 0.685], [250, 250, 250, 255]),
            ([0.52, 0.625, 0.92, 0.685], [100, 220, 30, 255]),
        ],
    );
    let complete = vec![
        b("完成养成", 0.999, [0.410, 0.309, 0.594, 0.339], w, h),
        b("将完成养成的优俊少女编入队伍吧！", 0.995, [0.207, 0.481, 0.662, 0.499], w, h),
        b("关闭", 1.0, [0.224, 0.637, 0.337, 0.669], w, h),
        b("团队编成", 1.0, [0.639, 0.639, 0.804, 0.666], w, h),
    ];
    assert!(matches!(
        classify_universal_screen(&f_mid, &m_mid, &complete),
        Some(UniversalScreenHit::ReturnHome { tag: 1, tap: (x, _) }) if x < 360
    ));

    // Negative guard: a generic modal mentioning "团队编成" + "关闭" without "完成养成"/"养成完成" must NOT return ReturnHome.
    let without_title = vec![
        b("确认", 0.99, [0.45, 0.31, 0.55, 0.34], w, h),
        b("关闭", 1.0, [0.224, 0.637, 0.337, 0.669], w, h),
        b("团队编成", 1.0, [0.639, 0.639, 0.804, 0.666], w, h),
    ];
    assert_eq!(classify_universal_screen(&f_mid, &m_mid, &without_title), None);
}

#[test]
fn reroll_modal_never_promotes_costs_or_ambiguous_wording_to_free() {
    let (w, h) = (720, 1280);
    let (f, m) = mk_frame(w, h, &[
        ([0.08, 0.89, 0.48, 0.95], [250, 250, 250, 255]),
        ([0.52, 0.89, 0.92, 0.95], [100, 220, 30, 255]),
    ]);
    let classify = |label| classify_universal_screen(&f, &m, &[
        b("重新获得因子", 0.99, [0.35, 0.25, 0.65, 0.28], w, h),
        b(label, 0.99, [0.25, 0.50, 0.75, 0.54], w, h),
        b("取消", 0.99, [0.22, 0.90, 0.34, 0.93], w, h),
        b("确定", 0.99, [0.64, 0.90, 0.78, 0.93], w, h),
    ]);
    use RerollCost::{NotTp, Tp, Unread};
    for (text, cost) in [("免费重随", Tp(0)), ("通行证已生效", Tp(0)), ("是否消耗30TP？", Tp(30)),
        ("是否重新获得？", Unread), ("免费机会已用完", Unread), ("非免费重随", Unread), ("免费消耗", Unread),
        ("免费 tp?", Unread), ("是否使用通行证重新获得？", Unread), ("通行证 金币", NotTp),
        ("免费 胡萝卜30 TP?", NotTp), ("免费 宝石30 宝石10", NotTp), ("免费 tp 0 / 马尼500", NotTp)]
    {
        assert!(matches!(classify(text), Some(UniversalScreenHit::FactorConfirmReroll { cost: read, .. }) if read == cost), "{text}");
    }
}

#[test]
fn club_name_on_the_reward_page_is_not_a_question() {
    let (w, h) = (720, 1280);
    let (frame, mapper) = mk_frame(w, h, &[([0.31, 0.892, 0.69, 0.948], [100, 220, 30, 255])]);
    let mut boxes = vec![
        b("获得奖励", 0.99, [0.263, 0.021, 0.744, 0.085], w, h),
        b("亲密度等级", 0.99, [0.051, 0.109, 0.211, 0.130], w, h),
        b("所属社团", 0.99, [0.099, 0.473, 0.222, 0.493], w, h),
        b("今天放弃了吗？", 0.99, [0.296, 0.472, 0.586, 0.493], w, h),
        b("下一页", 0.99, [0.438, 0.907, 0.565, 0.938], w, h),
    ];
    let advances = |boxes: &[OcrTextBox]| matches!(
        crate::structural_screen::classify_modal_ocr(&frame, &mapper, boxes), Some(UniversalScreenHit::SafeAdvance { .. }));
    assert!(advances(&boxes));
    boxes[3].rect_px.y += 60;
    assert!(!advances(&boxes));
}

#[test]
fn factor_choice_notice_needs_its_exact_panel() {
    let (w, h) = (720, 1280);
    let (frame, mapper) = mk_frame(w, h, &[([0.31, 0.625, 0.69, 0.68], [100, 220, 30, 255])]);
    let boxes = vec![
        b("因子选择", 0.98, [0.411, 0.309, 0.592, 0.339], w, h),
        b("请选择希望获得的因子", 0.99, [0.332, 0.491, 0.668, 0.512], w, h),
        b("继续", 1.0, [0.442, 0.637, 0.560, 0.670], w, h),
    ];
    let classify = |boxes: &[OcrTextBox]| crate::structural_screen::classify_modal_ocr(&frame, &mapper, boxes);
    assert!(matches!(classify(&boxes), Some(UniversalScreenHit::SafeAdvance { tag: FACTOR_CHOICE_TAG, tap: (360, _) })));
    for i in 0..3 {
        let mut missing = boxes.clone();
        missing.remove(i);
        assert_eq!(classify(&missing), None, "{i}");
    }
    let mut other = boxes.clone();
    other.push(b("消耗30胡萝卜", 0.6, [0.35, 0.55, 0.65, 0.58], w, h));
    assert_eq!(classify(&other), None);
}

#[test]
fn factor_modal_price_and_identity_ignore_text_outside_the_body() {
    let (w, h) = (540, 960);
    let (frame, mapper) = mk_frame(w, h, &[
        ([0.08, 0.63, 0.48, 0.69], [250, 250, 250, 255]),
        ([0.52, 0.63, 0.92, 0.69], [100, 220, 30, 255]),
    ]);
    let mut boxes = [
        b("重新获得因子确认", 0.99, [0.35, 0.31, 0.65, 0.34], w, h),
        b("是否消耗30TP？", 0.99, [0.25, 0.45, 0.75, 0.48], w, h),
        b("取消", 0.99, [0.22, 0.64, 0.34, 0.67], w, h),
        b("确定", 0.99, [0.64, 0.64, 0.78, 0.67], w, h),
        b("免费重随", 0.99, [0.35, 0.25, 0.65, 0.28], w, h),
        b("扣除马尼×500", 0.99, [0.22, 0.70, 0.34, 0.73], w, h),
    ];
    assert!(matches!(
        crate::structural_screen::classify_modal_ocr(&frame, &mapper, &boxes),
        Some(UniversalScreenHit::FactorConfirmReroll { cost: RerollCost::Tp(30), .. })
    ));
    boxes[0].text = "选择因子".into();
    boxes[1].text = "是否确认选择当前因子？".into();
    boxes[4].text = "速度".into();
    assert!(factor_confirm_identity(&frame, &mapper, &boxes).unwrap().is_empty());
    boxes[4].rect_px = boxes[1].rect_px;
    let cues = factor_confirm_identity(&frame, &mapper, &boxes).unwrap();
    assert_eq!(cues.len(), 1);
    assert_eq!(cues[0].blue_stat, Some(0));
}

#[test]
fn camp_rest_is_confirmed_without_its_exact_wording() {
    let (w, h) = (720, 1280);
    let (f, m) = mk_frame(w, h, &[
        ([0.08, 0.63, 0.48, 0.69], [250, 250, 250, 255]),
        ([0.52, 0.63, 0.92, 0.69], [100, 220, 30, 255]),
    ]);
    let read = |extra: &[OcrTextBox]| {
        let mut boxes = vec![b("取消", 0.99, [0.22, 0.64, 0.34, 0.67], w, h), b("确定", 0.99, [0.64, 0.64, 0.78, 0.67], w, h)];
        boxes.extend_from_slice(extra);
        matches!(classify_universal_screen(&f, &m, &boxes), Some(UniversalScreenHit::SafeAdvance { tag: SUMMER_REST_TAG, .. }))
    };
    assert!(read(&[b("休息&", 0.70, [0.40, 0.38, 0.58, 0.41], w, h), b("外出", 0.95, [0.42, 0.41, 0.58, 0.44], w, h)]));
    // The wording of the game, in camp and on other days. Both take one turn.
    let turn = b("消耗回合数", 0.99, [0.2, 0.55, 0.4, 0.57], w, h);
    assert!(read(&[b("是否休息并外出？", 0.99, [0.3, 0.45, 0.7, 0.48], w, h), turn.clone()]));
    // Read from a real camp page: the red mark before a line becomes a character of it.
    let camp = [b("休息&外出确认", 0.984, [0.346, 0.310, 0.654, 0.338], w, h),
        b("是否休息并外出？", 0.990, [0.365, 0.488, 0.625, 0.509], w, h),
        b("①消耗回合数", 0.876, [0.383, 0.526, 0.586, 0.548], w, h),
        b("@回复体力，干劲提高1个段位", 0.943, [0.251, 0.551, 0.711, 0.575], w, h)];
    assert!(read(&camp));
    // Anything else it would cost still keeps the button untouched.
    for cost in ["①消耗萝卜", "①消耗回合数和金币"] {
        let mut boxes = camp.to_vec();
        boxes[2] = b(cost, 0.876, [0.383, 0.526, 0.586, 0.548], w, h);
        assert!(!read(&boxes), "{cost}");
    }
    let checkbox = b("今后不再弹出该提示", 0.99, [0.35, 0.59, 0.70, 0.61], w, h);
    let rest = [b("是否休息回复体力？", 0.99, [0.3, 0.45, 0.7, 0.48], w, h), turn, checkbox,
        b("取消", 0.99, [0.22, 0.64, 0.34, 0.67], w, h), b("确定", 0.99, [0.64, 0.64, 0.78, 0.67], w, h)];
    assert!(matches!(crate::structural_screen::classify_modal_ocr(&f, &m, &rest),
        Some(UniversalScreenHit::SafeAdvance { tag: SUMMER_REST_TAG, .. })));
    // The lobby behind another question is not the question.
    assert!(!read(&[b("休息", 0.99, [0.10, 0.79, 0.25, 0.82], w, h), b("进行吗？", 0.99, [0.3, 0.45, 0.7, 0.48], w, h)]));
    assert!(!read(&[b("建议休息，仍要参赛吗？", 0.99, [0.2, 0.45, 0.8, 0.48], w, h)]));
    assert!(!read(&[b("消耗道具休息", 0.99, [0.2, 0.45, 0.8, 0.48], w, h)]));
}

#[test]
fn inheritance_disc_needs_no_lettering() {
    let disc = ([0.36, 0.75, 0.64, 0.88], [252, 175, 35, 255]);
    for (log, seen) in [([162, 159, 164, 255], Some((360, 1053))), ([255, 255, 255, 255], None)] {
        let (f, m) = mk_frame(720, 1280, &[disc, ([0.70, 0.93, 0.95, 1.0], log)]);
        assert_eq!(crate::structural_screen::inheritance_button(&f, &m), seen);
    }
    // The orange tiles of the arcade, seen on 24 December, go across the whole page.
    let floor = ([0.0, 0.83, 1.0, 0.88], [252, 160, 35, 255]);
    let (f, m) = mk_frame(720, 1280, &[floor, ([0.70, 0.93, 0.95, 1.0], [162, 159, 164, 255])]);
    assert_eq!(crate::structural_screen::inheritance_button(&f, &m), None);
}

#[test]
fn exam_score_page_is_a_result_not_a_skill_shop() {
    let (w, h) = (720, 1280);
    let (frame, mapper) = mk_frame(w, h, &[([0.31, 0.892, 0.69, 0.948], [100, 220, 30, 255])]);
    let boxes = vec![
        b("训练员", 0.999, [0.401, 0.013, 0.593, 0.054], w, h),
        b("技能考试！", 0.893, [0.364, 0.056, 0.699, 0.096], w, h),
        b("获得分数", 0.996, [0.051, 0.141, 0.164, 0.163], w, h),
        b("获得技能", 0.996, [0.085, 0.367, 0.228, 0.391], w, h),
        b("总分", 1.0, [0.088, 0.607, 0.150, 0.627], w, h),
        b("下一页", 0.999, [0.438, 0.907, 0.565, 0.938], w, h),
    ];
    let modal = |boxes: &[OcrTextBox]| crate::structural_screen::classify_modal_ocr(&frame, &mapper, boxes);
    assert_eq!(crate::structural_screen::classify_career_screen_ocr(&frame, &mapper, &boxes), None);
    assert!(matches!(modal(&boxes), Some(UniversalScreenHit::SafeAdvance { .. })));
    // Without its heading the page names a skill and stays blocked.
    let untitled: Vec<_> = boxes.into_iter().filter(|b| b.text != "获得分数").collect();
    assert_eq!(modal(&untitled), None);
}

#[test]
fn text_is_solid_only_after_the_dialog_has_faded_in() {
    let (w, h) = (720, 1280);
    let line = [0.30, 0.38, 0.70, 0.40];
    for (rgb, solid) in [([0x79, 0x40, 0x16, 255], true), ([222, 208, 200, 255], false)] {
        // Letters cover a third of their line.
        let strokes: Vec<_> = (0..12).map(|i| {
            let x = 0.30 + f64::from(i) * 0.0333;
            ([x, 0.38, x + 0.0111, 0.40], rgb)
        }).collect();
        let (frame, _) = mk_frame(w, h, &strokes);
        assert_eq!(super::is_solid_text(&frame, b("x", 0.99, line, w, h).rect_px), solid);
    }
}

#[test]
fn a_goal_race_that_needs_a_win_or_places_is_left_to_the_lobby() {
    let (w, h) = (720, 1280);
    let (frame, mapper) = mk_frame(w, h, &[
        ([0.08, 0.69, 0.48, 0.74], [250, 250, 250, 255]),
        ([0.52, 0.69, 0.92, 0.74], [100, 220, 30, 255]),
    ]);
    let line = |text, y| b(text, 0.99, [0.20, y, 0.80, y + 0.02], w, h);
    let buttons = [b("取消", 0.99, [0.25, 0.70, 0.35, 0.73], w, h), b("前往赛事", 0.99, [0.64, 0.70, 0.80, 0.73], w, h)];
    for (title, lines) in [
        ("无法参加目标赛事", ["现处于零胜段位，无法参加目标赛事。", "在比赛中获得胜利提高段位吧。"]),
        ("目标达成次数不足", ["未达成目标赛事的战绩要求。", "还需在重赏赛事2次进入第3，努力达成吧。"]),
    ] {
        let mut page = vec![line(title, 0.25), line(lines[0], 0.40), line(lines[1], 0.44), line("距离目标期限还剩3回合", 0.50)];
        page.extend(buttons.clone());
        // The lobby behind the dialog can still be read.
        page.push(b("技能", 0.90, [0.80, 0.78, 0.88, 0.80], w, h));
        for hit in [classify_universal_screen(&frame, &mapper, &page), crate::structural_screen::classify_modal_ocr(&frame, &mapper, &page)] {
            assert!(matches!(hit, Some(UniversalScreenHit::SafeDismiss { tag: GOAL_RACE_TAG, tap: (215, 915) })), "{title}: {hit:?}");
        }
        page.retain(|b| b.text != "前往赛事");
        assert!(classify_universal_screen(&frame, &mapper, &page).is_none(), "{title}");
    }
}

/// Both forms of the last question: after a reroll, and without one.
#[test]
fn the_last_question_is_known_with_and_without_a_reroll() {
    let (w, h) = (720, 1280);
    let (frame, mapper) = mk_frame(w, h, &[
        ([0.08, 0.895, 0.48, 0.955], [250, 250, 250, 255]),
        ([0.52, 0.895, 0.92, 0.955], [100, 220, 30, 255]),
    ]);
    for (title, line) in [("选择因子确认", "确定后将无法变更因子"), ("确定因子确认", "确定后将无法重新获得因子")] {
        let mut boxes = vec![
            b(title, 0.99, [0.33, 0.03, 0.67, 0.07], w, h),
            b("是否确定获得该因子？", 0.99, [0.30, 0.82, 0.70, 0.845], w, h),
            b(line, 0.99, [0.28, 0.85, 0.72, 0.875], w, h),
            b("取消", 0.99, [0.22, 0.91, 0.34, 0.94], w, h),
            b("确定", 0.99, [0.64, 0.91, 0.78, 0.94], w, h),
        ];
        let read = |boxes: &[OcrTextBox]| crate::structural_screen::classify_modal_ocr(&frame, &mapper, boxes);
        assert_eq!(read(&boxes), Some(UniversalScreenHit::FactorConfirmAccept {
            tap: (510, 1183), cancel: (201, 1183), tag: crate::factor_scan::CHOICE_CONFIRM_TAG }), "{title}");
        boxes.remove(1);
        assert_eq!(read(&boxes), None, "{title}");
    }
}

/// 28 December: the first concert of an account cannot be passed over beforehand, and leaving it asks once more.
#[test]
fn leaving_a_concert_is_confirmed_in_landscape() {
    let (w, h) = (1280, 720);
    let read = |paints: &[([f64; 4], [u8; 4])], boxes: &[OcrTextBox]| {
        let (frame, _) = mk_frame(w, h, paints);
        let mapper = ViewportMapper::detect_from_rgba(w, h, &frame.bytes).unwrap();
        assert!(mapper.is_full_width_landscape());
        crate::structural_screen::classify_modal_ocr(&frame, &mapper, boxes)
    };
    let backdrop = ([0.0, 0.0, 1.0, 1.0], [70, 90, 120, 255]);
    // The entry in the open menu of the concert, then its question. Both as read from the game.
    let menu = [backdrop, ([0.92, 0.47, 0.975, 0.97], [253, 253, 253, 255])];
    assert!(matches!(read(&menu, &[b("跳过", 0.95, [0.932, 0.565, 0.962, 0.59], w, h)]),
        Some(UniversalScreenHit::SafeAdvance { tag: 25, tap: (1211, 415) })));
    let dialog = [backdrop, ([0.224, 0.14, 0.773, 0.864], [250, 250, 250, 255]), ([0.512, 0.717, 0.732, 0.82], [120, 205, 10, 255])];
    let mut boxes = vec![b("跳过确认", 0.999, [0.446, 0.158, 0.550, 0.215], w, h),
        b("即将跳过演出", 0.999, [0.441, 0.361, 0.557, 0.401], w, h),
        b("是否确认执行？", 0.996, [0.432, 0.407, 0.560, 0.447], w, h),
        b("今后不再弹出该提示", 1.0, [0.439, 0.575, 0.612, 0.621], w, h),
        b("该内容随时可在选项进行更改", 0.997, [0.391, 0.650, 0.606, 0.688], w, h),
        b("取消", 1.0, [0.343, 0.744, 0.408, 0.800], w, h),
        b("确定", 1.0, [0.591, 0.744, 0.654, 0.797], w, h)];
    let Some(UniversalScreenHit::SafeAdvance { tag: SKIP_CONFIRM_TAG, tap }) = read(&dialog, &boxes) else { panic!("not confirmed") };
    assert!((756..838).contains(&tap.0) && (535..575).contains(&tap.1), "{tap:?}");
    boxes.push(b("消耗萝卜", 0.95, [0.44, 0.47, 0.56, 0.50], w, h));
    assert_eq!(read(&dialog, &boxes), None);
    boxes.pop();
    // Another question in landscape stays the player's.
    boxes[0] = b("确认", 0.999, [0.446, 0.158, 0.550, 0.215], w, h);
    assert_eq!(read(&dialog, &boxes), None);
}

#[test]
fn a_pink_concert_button_does_not_cancel_the_green_reward_advance() {
    for (w, h) in [(540, 960), (720, 1280), (1080, 1920)] {
        let test = |color, warning: &str| {
            let (f, m) = mk_frame(w, h, &[
                ([0.102, 0.945, 0.478, 0.982], color),
                // White lettering and a bright picture on the pink button.
                ([0.218, 0.951, 0.356, 0.971], [255; 4]),
                ([0.117, 0.916, 0.335, 0.950], [60; 4]),
                ([0.525, 0.948, 0.88, 0.981], [108, 210, 35, 255]),
            ]);
            let boxes = [
                b("获得道具", 0.99, [0.04, 0.49, 0.15, 0.51], w, h),
                b("前往演出", 0.99, [0.218, 0.948, 0.356, 0.971], w, h),
                b(warning, 0.99, [0.20, 0.6, 0.40, 0.65], w, h),
            ];
            let (x, y) = (w * 713 / 1000, h * 966 / 1000);
            assert!(has_left_white_pill(&f, &m, StageRect { x, y, width: 1, height: 1 }));
            has_modal_choice(&f, &m, &boxes, (x as i32, y as i32), false)
        };
        let pink = [255, 80, 137, 255];
        assert!(!test(pink, "加成"));
        assert!(test(pink, "取消"));
        assert!(test(pink, "重新挑战"));
        assert!(test([245; 4], "加成"));
    }
}
