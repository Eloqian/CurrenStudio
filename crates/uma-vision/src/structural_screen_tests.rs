use super::*;
use std::sync::Arc;
use uma_core::PixelFormat;
#[path = "structural_screen/story_tests.rs"]
mod story_tests;
#[path = "chrome/tests.rs"]
mod chrome_tests;
#[path = "formation_modal/tests.rs"]
mod formation_tests;

fn mk(w: u32, h: u32, paints: &[([f64; 4], [u8; 4])]) -> (Frame, ViewportMapper) {
    let mut bytes = vec![60u8; (w * h * 4) as usize];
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
        Frame {
            frame_id: 1,
            width: w,
            height: h,
            format: PixelFormat::Rgba8,
            captured_at_ms: 0,
            bytes: Arc::from(bytes),
        },
        ViewportMapper::from_size(w, h).unwrap(),
    )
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
fn fast_event_choice_matches_1_to_5_choices_and_rejects_lobby_and_dialogue() {
    let (w, h) = (720, 1280);
    let base_bar = [
        ([0.255, 0.958, 0.460, 0.992], [140, 200, 40, 255]),
        ([0.475, 0.958, 0.685, 0.992], [90, 125, 30, 255]),
        ([0.715, 0.938, 0.815, 0.990], [248, 248, 248, 255]),
        ([0.380, 0.962, 0.435, 0.988], [255; 4]),
        ([0.740, 0.950, 0.765, 0.978], [150, 95, 45, 255]),
        ([0.845, 0.938, 0.945, 0.990], [248, 248, 248, 255]),
        ([0.870, 0.950, 0.891, 0.978], [150, 95, 45, 255]),
    ];
    // 3-choice GM 3-Goddess layout (green, yellow, pink).
    let mut gm3 = base_bar.to_vec();
    gm3.extend([
        ([0.04, 0.443, 0.95, 0.507], [250, 250, 250, 255]),
        ([0.05, 0.450, 0.09, 0.495], [150, 220, 50, 255]),
        ([0.04, 0.530, 0.95, 0.594], [250, 250, 250, 255]),
        ([0.05, 0.538, 0.09, 0.582], [255, 205, 24, 255]),
        ([0.04, 0.618, 0.95, 0.682], [250, 250, 250, 255]),
        ([0.05, 0.625, 0.09, 0.672], [255, 131, 182, 255]),
    ]);
    let (f3, m3) = mk(w, h, &gm3);
    assert_eq!(probe_fast_scene(&f3, &m3), Some((SceneId::EventChoice, 0xF670)));

    // 1-choice and 5-choice.
    let mut c1 = base_bar.to_vec();
    c1.extend([
        ([0.04, 0.618, 0.95, 0.682], [250, 250, 250, 255]),
        ([0.05, 0.625, 0.09, 0.672], [150, 220, 50, 255]),
    ]);
    let (f1, m1) = mk(w, h, &c1);
    assert_eq!(probe_fast_scene(&f1, &m1), Some((SceneId::EventChoice, 0xF670)));

    let mut c5 = base_bar.to_vec();
    for (i, [y0, y1]) in CHOICE_BANDS.into_iter().enumerate() {
        c5.push(([0.04, y0, 0.95, y1], [250, 250, 250, 255]));
        let color = if i == 0 { [150, 220, 50, 255] } else { [255, 205, 24, 255] };
        c5.push(([0.05, y0 + 0.008, 0.09, y1 - 0.008], color));
    }
    let (f5, m5) = mk(w, h, &c5);
    assert_eq!(probe_fast_scene(&f5, &m5), Some((SceneId::EventChoice, 0xF670)));

    // Shorten can stay green during an event. The choice rows distinguish dialogue.
    let (f_dlg, m_dlg) = mk(w, h, &base_bar);
    assert_eq!(probe_fast_scene(&f_dlg, &m_dlg), None);
    c1[1] = ([0.475, 0.958, 0.685, 0.992], [140, 220, 40, 255]);
    let (event, mapper) = mk(2160, 3840, &c1);
    assert_eq!(probe_fast_scene(&event, &mapper), Some((SceneId::EventChoice, 0xF670)));

    // Rejects a solid white bottom footer (e.g. SkillPurchase cards + colored badges).
    let shop = vec![
        ([0.0, 0.93, 1.0, 1.0], [250, 250, 250, 255]),
        ([0.04, 0.618, 0.95, 0.682], [250, 250, 250, 255]),
        ([0.05, 0.625, 0.09, 0.672], [150, 220, 50, 255]),
    ];
    let (f_shop, m_shop) = mk(w, h, &shop);
    assert_eq!(probe_fast_scene(&f_shop, &m_shop), None);
}

#[test]
fn structural_modal_and_career_fallbacks_handle_veteran_stamina_downloads_and_finals() {
    let (w, h) = (720, 1280);
    let (fv, mv) = mk(w, h, &[([0.30, 0.89, 0.70, 0.95], [248, 248, 248, 255])]);
    let vet_boxes = vec![
        ocr("养成信息", [0.68, 0.41, 0.88, 0.44], w, h),
        ocr("继承", [0.40, 0.41, 0.56, 0.44], w, h),
        ocr("因子", [0.22, 0.41, 0.36, 0.44], w, h),
        ocr("关闭", [0.44, 0.90, 0.56, 0.93], w, h),
    ];
    assert!(matches!(
        classify_structural_modal_ocr(&fv, &mv, &vet_boxes),
        Some(UniversalScreenHit::SafeDismiss { tag: 21, .. })
    ));

    let (fm, mm) = mk(
        w,
        h,
        &[
            ([0.08, 0.63, 0.48, 0.69], [248, 248, 248, 255]),
            ([0.52, 0.63, 0.92, 0.69], [100, 220, 30, 255]),
        ],
    );
    for (tag, boxes) in [
        (16u16, vec![ocr("追加数据下载", [0.3, 0.3, 0.7, 0.34], w, h), ocr("确定", [0.64, 0.64, 0.78, 0.67], w, h)]),
        (17, vec![ocr("今后不再弹出该提示", [0.3, 0.45, 0.7, 0.49], w, h), ocr("确定", [0.64, 0.64, 0.78, 0.67], w, h)]),
        (18, vec![ocr("好友协助卡今日剩余借用次数为3次", [0.2, 0.45, 0.8, 0.49], w, h), ocr("确定", [0.64, 0.64, 0.78, 0.67], w, h)]),
    ] {
        assert!(matches!(classify_structural_modal_ocr(&fm, &mm, &boxes), Some(UniversalScreenHit::SafeAdvance { tag: t, .. }) if t == tag));
    }
    let mode = [
        ocr("选择养成模式", [0.3, 0.3, 0.7, 0.34], w, h),
        ocr("确定", [0.64, 0.64, 0.78, 0.67], w, h),
    ];
    assert_eq!(classify_structural_modal_ocr(&fm, &mm, &mode), None);
    assert_eq!(classify_modal_ocr(&fm, &mm, &mode), None);
    let tp3 = vec![
        ocr("回复训练值", [0.35, 0.30, 0.65, 0.34], w, h),
        ocr("活力饮料30", [0.25, 0.45, 0.55, 0.49], w, h),
        ocr("取消", [0.22, 0.64, 0.34, 0.67], w, h),
    ];
    assert_eq!(
        classify_structural_modal_ocr(&fm, &mm, &tp3),
        Some(UniversalScreenHit::StaminaModal { tag: 3 })
    );
    let (f4, m4) = mk(w, h, &[([0.30, 0.62, 0.70, 0.68], [248, 248, 248, 255])]);
    let tp4 = vec![
        ocr("回复训练值", [0.35, 0.30, 0.65, 0.34], w, h),
        ocr("训练值已回复", [0.30, 0.45, 0.70, 0.49], w, h),
        ocr("关闭", [0.44, 0.64, 0.56, 0.67], w, h),
    ];
    assert!(matches!(classify_structural_modal_ocr(&f4, &m4, &tp4), Some(UniversalScreenHit::SafeDismiss { tag: 23, .. })));
    let tp4_cn = vec![
        ocr("回复训练值", [0.39, 0.31, 0.61, 0.34], w, h),
        ocr("使用1个能量饮料30", [0.35, 0.48, 0.66, 0.51], w, h),
        ocr("回复30训练值", [0.39, 0.51, 0.61, 0.53], w, h),
        ocr("20/100", [0.44, 0.54, 0.55, 0.56], w, h),
        ocr("50/100", [0.76, 0.54, 0.87, 0.56], w, h),
        ocr("关闭", [0.44, 0.64, 0.56, 0.67], w, h),
    ];
    assert!(matches!(classify_modal_ocr(&f4, &m4, &tp4_cn), Some(UniversalScreenHit::SafeDismiss { tag: 23, .. })));
    let tp2_guard = vec![
        ocr("回复训练值", [0.35, 0.30, 0.65, 0.34], w, h),
        ocr("能量饮料30", [0.25, 0.45, 0.55, 0.49], w, h),
        ocr("使用", [0.80, 0.45, 0.89, 0.48], w, h),
        ocr("关闭", [0.44, 0.64, 0.56, 0.67], w, h),
    ];
    assert_eq!(classify_structural_modal_ocr(&f4, &m4, &tp2_guard), None);

    let finals = vec![
        ocr("休息", [0.10, 0.78, 0.22, 0.81], w, h),
        ocr("技能", [0.78, 0.78, 0.88, 0.81], w, h),
        ocr("知识表", [0.55, 0.89, 0.68, 0.92], w, h),
        ocr("比赛", [0.78, 0.89, 0.90, 0.92], w, h),
    ];
    let (lit, lit_map) = mk(w, h, &[([0.72, 0.94, 0.82, 0.99], [255, 255, 255, 255])]);
    assert_eq!(classify_career_screen_ocr(&lit, &lit_map, &finals), Some((SceneId::CultivationLobby, 0xF6B0)));
    // Dialogue about skill points under the 训练员技能考试 banner is no lobby.
    assert_eq!(classify_career_screen_ocr(&fv, &mv, &finals), None);

    let alarm_opt = vec![
        ocr("重新挑战", [0.40, 0.24, 0.60, 0.27], w, h),
        ocr("是否使用闹钟进行重新挑战？", [0.28, 0.38, 0.71, 0.41], w, h),
        ocr("取消", [0.22, 0.64, 0.34, 0.67], w, h),
    ];
    assert_eq!(
        classify_career_screen_ocr(&fm, &mm, &alarm_opt),
        Some((SceneId::AlarmPrompt, 0xF6D0))
    );
}

#[test]
fn announcement_return_modal_and_home_with_bubble_are_classified_and_guarded() {
    let (w, h) = (720, 1280);
    let (f_ann, m_ann) = mk(w, h, &[([0.30, 0.89, 0.70, 0.96], [248, 248, 248, 255])]);
    let ann_boxes = vec![
        ocr("公告", [0.42, 0.04, 0.58, 0.08], w, h),
        ocr("返 回", [0.43, 0.91, 0.57, 0.94], w, h),
    ];
    assert!(matches!(
        classify_structural_modal_ocr(&f_ann, &m_ann, &ann_boxes),
        Some(UniversalScreenHit::SafeDismiss { tag: 22, .. })
    ));

    // Reject if a green confirm button is present or an active career label appears.
    let (f_green, m_green) = mk(
        w,
        h,
        &[
            ([0.10, 0.89, 0.48, 0.96], [248, 248, 248, 255]),
            ([0.52, 0.89, 0.90, 0.96], [100, 220, 30, 255]),
        ],
    );
    let mut ann_plus_green = ann_boxes.clone();
    ann_plus_green.push(ocr("确定", [0.65, 0.91, 0.77, 0.94], w, h));
    assert_eq!(classify_structural_modal_ocr(&f_green, &m_green, &ann_plus_green), None);
    let mut ann_plus_active = ann_boxes.clone();
    ann_plus_active.push(ocr("开始养成", [0.55, 0.80, 0.78, 0.84], w, h));
    assert_eq!(classify_structural_modal_ocr(&f_ann, &m_ann, &ann_plus_active), None);

    // Home with speech bubble & both live-full and vm2-relaunch "养成" placements.
    let (f_home, m_home) = mk(w, h, &[]);
    let home_boxes = vec![
        ocr("加强练习吧！", [0.45, 0.58, 0.75, 0.62], w, h),
        ocr("养成", [0.76, 0.835, 0.94, 0.881], w, h),
        ocr("强化编成", [0.04, 0.965, 0.17, 0.988], w, h),
        ocr("剧情", [0.23, 0.965, 0.31, 0.988], w, h),
        ocr("主页", [0.46, 0.967, 0.54, 0.988], w, h),
        ocr("赛事", [0.70, 0.970, 0.76, 0.987], w, h),
        ocr("招募", [0.85, 0.966, 0.93, 0.987], w, h),
    ];
    assert_eq!(
        classify_career_screen_ocr(&f_home, &m_home, &home_boxes),
        Some((SceneId::Home, 0xF6E0))
    );

    // Overlaid white/green modal on Home must NOT classify as Home.
    let mut home_with_modal = home_boxes;
    home_with_modal.push(ocr("关闭", [0.44, 0.89, 0.56, 0.93], w, h));
    assert_eq!(classify_career_screen_ocr(&f_ann, &m_ann, &home_with_modal), None);
}

#[test]
fn career_menu_modal_matches_and_guards_against_home_or_abandon() {
    let (w, h) = (720, 1280);
    let (frame, mapper) = mk(
        w,
        h,
        &[
            ([0.075, 0.40, 0.465, 0.47], [100, 220, 30, 255]),
            ([0.53, 0.40, 0.92, 0.47], [248, 248, 248, 255]),
            ([0.075, 0.49, 0.92, 0.56], [248, 248, 248, 255]),
            ([0.30, 0.69, 0.70, 0.75], [248, 248, 248, 255]),
        ],
    );
    let valid_boxes = vec![
        ocr("菜单", [0.45, 0.24, 0.55, 0.27], w, h),
        ocr("帮助·术语集", [0.19, 0.33, 0.52, 0.36], w, h),
        ocr("保存并退出", [0.22, 0.42, 0.42, 0.45], w, h),
        ocr("放弃", [0.72, 0.42, 0.83, 0.45], w, h),
        ocr("选项", [0.72, 0.61, 0.83, 0.63], w, h),
        ocr("关闭", [0.44, 0.70, 0.56, 0.73], w, h),
    ];
    let hit = probe_career_menu_modal(&frame, &mapper, &valid_boxes).expect("career menu modal should match");
    assert_eq!(hit.return_home, (230, 556));
    assert_eq!(hit.close, (359, 915));
    assert_eq!(hit.formation, None);
    let formation = |extra: &[OcrTextBox]| {
        let mut boxes = valid_boxes.clone();
        boxes.extend_from_slice(extra);
        probe_career_menu_modal(&frame, &mapper, &boxes).unwrap().formation
    };
    let left = [0.18, 0.51, 0.38, 0.54];
    let mut info = ocr("编成信息", left, w, h);
    info.confidence = 0.90;
    assert_eq!(formation(&[info.clone(), valid_boxes[3].clone()]), Some(rect_center(info.rect_px)));
    assert_eq!(formation(&[info.clone(), info.clone()]), None);
    info.confidence = 0.89;
    assert_eq!(formation(&[info]), None);
    for text in ["放弃", "保存并退出", "编成信息确认"] {
        assert_eq!(formation(&[ocr(text, left, w, h)]), None);
    }
    for rect in [[0.72, 0.42, 0.83, 0.45], [0.65, 0.51, 0.85, 0.54],
                 [0.20, 0.58, 0.38, 0.61], [0.31, 0.70, 0.44, 0.73]] {
        assert_eq!(formation(&[ocr("编成信息", rect, w, h)]), None);
    }

    // Reject if career-specific marker is absent (Home menu or generic dialog).
    let no_marker: Vec<_> = valid_boxes.iter().filter(|b| !matches!(b.text.as_str(), "放弃" | "选项" | "帮助·术语集")).cloned().collect();
    assert_eq!(probe_career_menu_modal(&frame, &mapper, &no_marker), None);

    // Reject if loading overlay appears.
    let mut loading = valid_boxes.clone();
    loading.push(ocr("连接中", [0.40, 0.50, 0.60, 0.54], w, h));
    assert_eq!(probe_career_menu_modal(&frame, &mapper, &loading), None);

    // Reject if green return-home button is replaced by white abandon/title button.
    let mut abandon_only = valid_boxes;
    abandon_only.retain(|b| b.text != "保存并退出");
    abandon_only.push(ocr("放弃养成", [0.68, 0.42, 0.84, 0.45], w, h));
    assert_eq!(probe_career_menu_modal(&frame, &mapper, &abandon_only), None);
}

#[test]
fn abandon_skill_shop_modal_classifies_as_skill_purchase_f693() {
    let (w, h) = (720, 1280);
    let (frame, mapper) = mk(
        w,
        h,
        &[
            ([0.075, 0.622, 0.48, 0.684], [248, 248, 248, 255]),
            ([0.52, 0.622, 0.925, 0.684], [100, 220, 30, 255]),
        ],
    );
    let boxes = vec![
        ocr("确认", [0.45, 0.31, 0.55, 0.34], w, h),
        ocr("即将放弃获得技能回到首页", [0.30, 0.48, 0.70, 0.50], w, h),
        ocr("是否确认执行？", [0.38, 0.50, 0.61, 0.525], w, h),
        ocr("取消", [0.225, 0.638, 0.336, 0.668], w, h),
        ocr("确定", [0.664, 0.638, 0.777, 0.667], w, h),
    ];
    assert_eq!(
        classify_career_screen_ocr(&frame, &mapper, &boxes),
        Some((SceneId::SkillPurchase, 0xF693))
    );
}

#[test]
fn reward_claim_modal_with_alarm_clock_item_dismisses_cleanly() {
    let (w, h) = (720, 1280);
    let (frame, mapper) = mk(w, h, &[([0.32, 0.895, 0.68, 0.955], [248, 248, 248, 255])]);
    let boxes = vec![
        ocr("领取成功", [0.409, 0.036, 0.591, 0.067], w, h),
        ocr("闹钟", [0.221, 0.428, 0.292, 0.452], w, h),
        ocr("领取数", [0.245, 0.469, 0.328, 0.486], w, h),
        ocr("已获得以上奖励", [0.383, 0.856, 0.620, 0.879], w, h),
        ocr("关闭", [0.443, 0.910, 0.557, 0.939], w, h),
    ];
    assert!(matches!(
        classify_structural_modal_ocr(&frame, &mapper, &boxes),
        Some(UniversalScreenHit::SafeDismiss { tag: 24, .. })
    ));

    let story_unlock = vec![
        ocr("活动剧情解锁", [0.368, 0.038, 0.634, 0.065], w, h),
        ocr("特别训练", [0.370, 0.187, 0.665, 0.207], w, h),
        ocr("现可解锁活动剧情", [0.366, 0.858, 0.634, 0.878], w, h),
        ocr("关闭", [0.443, 0.910, 0.557, 0.939], w, h),
    ];
    assert!(matches!(
        classify_structural_modal_ocr(&frame, &mapper, &story_unlock),
        Some(UniversalScreenHit::SafeDismiss { tag: 24, .. })
    ));

    let mut missing_body = boxes.clone();
    missing_body.retain(|b| !matches!(b.text.as_str(), "已获得以上奖励" | "领取数"));
    assert_eq!(classify_structural_modal_ocr(&frame, &mapper, &missing_body), None);

    let mut with_cancel = boxes.clone();
    with_cancel.push(ocr("取消", [0.22, 0.91, 0.34, 0.94], w, h));
    assert_eq!(classify_structural_modal_ocr(&frame, &mapper, &with_cancel), None);

    let (f_green, m_green) = mk(
        w,
        h,
        &[
            ([0.10, 0.89, 0.48, 0.96], [248, 248, 248, 255]),
            ([0.52, 0.89, 0.90, 0.96], [100, 220, 30, 255]),
        ],
    );
    let mut with_green = boxes;
    with_green.push(ocr("确定", [0.65, 0.91, 0.77, 0.94], w, h));
    assert_eq!(classify_structural_modal_ocr(&f_green, &m_green, &with_green), None);
}

#[test]
fn generic_notice_and_universal_fallback_defer_to_protected_modals() {
    use UniversalScreenHit as U;
    let (w, h) = (360, 640);
    let (frame, mapper) = mk(w, h, &[
        ([0.08, 0.63, 0.48, 0.69], [248, 248, 248, 255]),
        ([0.52, 0.63, 0.92, 0.69], [100, 220, 30, 255]),
    ]);
    let mut boxes = vec![
        ocr("今后不再提示", [0.31, 0.45, 0.70, 0.49], w, h),
        ocr("确定", [0.64, 0.64, 0.78, 0.67], w, h),
        ocr("消耗30TP", [0.3, 0.37, 0.7, 0.41], w, h),
    ];
    for title in ["追加数据下载", "今后不再提示", "确认自动选择", "选择养成模式"] {
        boxes[0].text = title.into();
        assert_eq!(classify_structural_modal_ocr(&frame, &mapper, &boxes), None);
        assert_eq!(classify_modal_ocr(&frame, &mapper, &boxes), None);
    }
    boxes[0].text = "今后不再提示".into();
    boxes.push(ocr("重新获得因子", [0.30, 0.25, 0.70, 0.29], w, h));
    assert_eq!(classify_modal_ocr(&frame, &mapper, &boxes), None);
    boxes.push(ocr("取消", [0.22, 0.64, 0.34, 0.67], w, h));
    assert!(matches!(
        classify_modal_ocr(&frame, &mapper, &boxes),
        Some(U::FactorConfirmReroll { cost: crate::RerollCost::Tp(30), .. })
    ));
    boxes.truncate(2);
    boxes.push(ocr("服务器维护", [0.30, 0.25, 0.70, 0.29], w, h));
    assert!(matches!(classify_modal_ocr(&frame, &mapper, &boxes), Some(U::Maintenance { .. })));
}

#[test]
fn dont_show_again_ticks_unchecked_box_first_and_concert_skip_advances() {
    let (w, h) = (720, 1280);
    // White unchecked box to the left of `"今后不再提示"`, green confirm below right.
    let (f_un, m_un) = mk(
        w,
        h,
        &[
            ([0.24, 0.455, 0.295, 0.485], [248, 248, 248, 255]),
            ([0.52, 0.63, 0.92, 0.69], [100, 220, 30, 255]),
        ],
    );
    let ds_boxes = vec![
        ocr("今后不再提示", [0.31, 0.45, 0.70, 0.49], w, h),
        ocr("确定", [0.64, 0.64, 0.78, 0.67], w, h),
    ];
    match classify_structural_modal_ocr(&f_un, &m_un, &ds_boxes) {
        Some(UniversalScreenHit::SafeAdvance { tap, tag: 17 }) => {
            assert!(tap.0 < (w * 30 / 100) as i32 && tap.1 < (h * 52 / 100) as i32);
        }
        other => panic!("expected checkbox tap first, got {other:?}"),
    }

    // Once checked (green box), `"确定"` is clicked.
    let (f_chk, m_chk) = mk(
        w,
        h,
        &[
            ([0.24, 0.455, 0.295, 0.485], [90, 220, 40, 255]),
            ([0.52, 0.63, 0.92, 0.69], [100, 220, 30, 255]),
        ],
    );
    match classify_structural_modal_ocr(&f_chk, &m_chk, &ds_boxes) {
        Some(UniversalScreenHit::SafeAdvance { tap, tag: 17 }) => {
            assert!(tap.0 > (w * 55 / 100) as i32 && tap.1 > (h * 60 / 100) as i32);
        }
        other => panic!("expected confirm tap once checked, got {other:?}"),
    }

    // Concert / Winning Live skip prompt (`跳过演唱会` + `"跳过"`).
    let (f_con, m_con) = mk(w, h, &[([0.52, 0.63, 0.92, 0.69], [100, 220, 30, 255])]);
    let con_boxes = vec![
        ocr("是否跳过演唱会？", [0.28, 0.42, 0.72, 0.46], w, h),
        ocr("跳过", [0.66, 0.64, 0.78, 0.67], w, h),
    ];
    assert!(matches!(
        classify_structural_modal_ocr(&f_con, &m_con, &con_boxes),
        Some(UniversalScreenHit::SafeAdvance { tag: 25, .. })
    ));
}

#[test]
fn choice_span_requires_one_green_start_and_a_contiguous_bottom_suffix() {
    let span = |rows: &[u8; 5]| {
        let mut paints = Vec::new();
        for ([y0, y1], row) in CHOICE_BANDS.into_iter().zip(rows) {
            let color = match row {
                1 => [150, 220, 50, 255],
                2 => [255, 205, 24, 255],
                _ => continue,
            };
            paints.push(([0.04, y0, 0.95, y1], [250, 250, 250, 255]));
            paints.push(([0.05, y0 + 0.008, 0.09, y1 - 0.008], color));
        }
        let (frame, mapper) = mk(360, 640, &paints);
        probe_event_choice_span(&frame, &mapper)
    };
    for start in 0..5 {
        let mut rows = [0; 5];
        rows[start] = 1;
        rows[start + 1..].fill(2);
        assert_eq!(span(&rows), Some(start..5));
    }
    for rows in [[0,1,2,0,2], [0,2,1,2,2], [0,0,1,1,2], [0,0,1,2,0], [0,0,0,2,2]] {
        assert_eq!(span(&rows), None);
    }
    // A selected goal race card fills the two bottom rows of the same column.
    let (card, mapper) = mk(360, 640, &[
        ([0.04, 0.530, 0.95, 0.682], [250, 250, 250, 255]), ([0.03, 0.550, 0.35, 0.574], [225, 50, 40, 255]),
        ([0.03, 0.550, 0.063, 0.574], [140, 200, 30, 255]), ([0.05, 0.590, 0.34, 0.650], [150, 125, 220, 255]),
    ]);
    assert_eq!(probe_event_choice_span(&card, &mapper), None);
}
