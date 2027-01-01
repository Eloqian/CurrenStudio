//! Strictly guarded universal classifier for settlement screens, factor confirms, and derailment modals.

use uma_core::{Frame, StageRect, ViewportMapper};

use crate::color_probe::{HsvRange, hsv, samples};
use crate::region::Crop;
use crate::OcrTextBox;

const HSV_SAMPLES: f32 = 512.0;

mod factor;
mod guide;
mod helpers;
mod notice;
mod resume;

pub use factor::{FactorIdentityCue, factor_confirm_identity, reroll_balance};
pub use helpers::{
    AUTH_HOLD_TAG, CLIENT_UPDATE_TAG, CONFLICT_HOLD_TAG, DATE_CHANGE_TAG, LIMITED_SHOP_TAG, MAINTENANCE_TAG,
    PARENT_GONE_TAG, REWARD_ADVANCE_TAG, SAVE_VOID_TAG, SERVER_DOWN_TAG, SystemNotice, system_notice,
    has_left_white_pill, has_protected_modal_text, is_auto_select_legacy_modal,
    is_borrow_confirm_modal, is_career_mode_select,
    is_account_takeover_text, is_date_change_notice, is_limited_shop_notice, is_takeover_or_auth_modal, login_conflict_exit,
};
pub use notice::{DOWNLOAD_TAG, NEWS_TAG, PASS_NOTICE_TAG, download_progress};
pub(crate) use guide::guide_page;
pub(crate) use notice::download_question;
pub(crate) use helpers::{ModalText, story_home};

pub const RESUME_CAREER_TAG: u16 = 8;
pub const SKIP_CONFIRM_TAG: u16 = 9;
pub const SUMMER_REST_TAG: u16 = 12;
pub const LOGIN_RECEIPT_TAG: u16 = 31;
pub const FACTOR_CHOICE_TAG: u16 = 32;
pub const GOAL_FANS_TAG: u16 = 33;
pub const GUIDE_PAGE_TAG: u16 = 34;
pub const GOAL_RACE_TAG: u16 = 35;

const DERAIL_MARKERS: &[&str] = &["活动首页", "前往活动", "关注训练员", "活動首頁", "關注訓練員"];

const ACTIVE_SCREEN_EXCLUSIONS: &[&str] = &[
    "当前技能点数", "技能获取", "养成结束！", "开始养成", "养成开始",
    "训练", "失败率", "闹钟", "重新获得因子", "确定因子",
    "查看结果", "前往赛事", "更改战术", "赛事一览", "编成", "继承",
    "体力", "干劲", "保健室", "医务室", "女神", "菜单", "主页面",
    "扭蛋", "社团", "竞赛", "最终确认", "选择剧本", "选择养成", "选择好友协助卡", "选择协助卡", "选择外出角色",
    "移籍", "殿堂优俊少女",
];

/// What the question before a reroll says about its price.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RerollCost {
    /// Nothing legible. The page behind it has printed the price too.
    Unread,
    Tp(u32),
    /// Jewels, carrots or coins.
    NotTp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UniversalScreenHit {
    Loading,
    SafeAdvance { tap: (i32, i32), tag: u16 },
    ConnectionError { tap: (i32, i32), tag: u16 },
    ReturnHome { tap: (i32, i32), tag: u16 },
    FactorConfirmAccept { tap: (i32, i32), cancel: (i32, i32), tag: u16 },
    FactorConfirmReroll { tap: (i32, i32), cancel: (i32, i32), cost: RerollCost, tag: u16 },
    Maintenance { tag: u16 },
    StaminaModal { tag: u16 },
    SafeDismiss { tap: (i32, i32), tag: u16 },
    SafeClose { tap: (i32, i32), tag: u16 },
}

fn box_center_i32(r: StageRect) -> (i32, i32) {
    (
        r.x.saturating_add(r.width / 2) as i32,
        r.y.saturating_add(r.height / 2) as i32,
    )
}

fn padded_button_rect(frame: &Frame, r: StageRect) -> StageRect {
    let pad_x = (frame.width * 4 / 100).max(4);
    let pad_y = (frame.height * 12 / 1000).max(2);
    let x0 = r.x.saturating_sub(pad_x);
    let y0 = r.y.saturating_sub(pad_y);
    let x1 = r.x.saturating_add(r.width).saturating_add(pad_x).min(frame.width);
    let y1 = r.y.saturating_add(r.height).saturating_add(pad_y).min(frame.height);
    StageRect {
        x: x0,
        y: y0,
        width: x1.saturating_sub(x0).max(1),
        height: y1.saturating_sub(y0).max(1),
    }
}

fn has_padded_hsv(frame: &Frame, rect: StageRect, range: HsvRange, min_cov: f32) -> bool {
    let Some(crop) = Crop::new(frame, padded_button_rect(frame, rect)) else {
        return false;
    };
    let hits = samples(&crop).filter(|&rgb| range.contains(hsv(rgb))).count();
    (hits as f32 / HSV_SAMPLES) >= min_cov
}

pub fn is_green_button(frame: &Frame, rect: StageRect) -> bool {
    const GREEN: HsvRange = HsvRange {
        hue_deg: [65.0, 125.0],
        saturation: [0.45, 1.0],
        value: [0.65, 1.0],
    };
    has_padded_hsv(frame, rect, GREEN, 0.35)
}

/// A green button the game does not accept yet. Its colour is the same but dim.
pub fn is_disabled_green_button(frame: &Frame, rect: StageRect) -> bool {
    const DIM: HsvRange = HsvRange {
        hue_deg: [65.0, 125.0],
        saturation: [0.45, 1.0],
        value: [0.35, 0.62],
    };
    has_padded_hsv(frame, rect, DIM, 0.35)
}

pub fn is_white_button(frame: &Frame, rect: StageRect) -> bool {
    const WHITE: HsvRange = HsvRange {
        hue_deg: [0.0, 360.0],
        saturation: [0.0, 0.22],
        value: [0.72, 1.0],
    };
    has_padded_hsv(frame, rect, WHITE, 0.35)
}

/// The dark letters of a dialog. While it fades in, its text is pale but readable.
pub fn is_solid_text(frame: &Frame, rect: StageRect) -> bool {
    Crop::new(frame, rect).is_some_and(|crop| {
        let dark = samples(&crop).filter(|&rgb| hsv(rgb).v <= 0.60).count();
        dark as f32 / HSV_SAMPLES >= 0.10
    })
}

pub(crate) fn any_contains(boxes: &[OcrTextBox], min_conf: f32, needles: &[&str]) -> bool {
    boxes.iter().any(|b| {
        b.confident_text(min_conf)
            .is_some_and(|t| needles.iter().any(|n| t.contains(n)))
    })
}

pub(crate) fn unique_label(
    boxes: &[OcrTextBox],
    min_conf: f32,
    predicate: impl Fn(&OcrTextBox, &str) -> bool,
) -> Option<&OcrTextBox> {
    let mut hits = boxes.iter().filter(|b| {
        b.confident_text(min_conf)
            .is_some_and(|t| predicate(b, t))
    });
    let first = hits.next()?;
    hits.next().is_none().then_some(first)
}

fn generic_advance<'a>(frame: &Frame, boxes: &'a [OcrTextBox]) -> Option<&'a OcrTextBox> {
    unique_label(boxes, 0.90, |b, t| {
        b.rect_px.y + b.rect_px.height / 2 >= frame.height * 58 / 100
            && matches!(t, "下一页" | "下一步" | "继续" | "确定" | "OK")
            && is_green_button(frame, b.rect_px)
    })
}

/// A calibrated advance must also respect the dialog's negative evidence.
/// Positively identified race standings pair a white retry button with Next;
/// preserve that standings target while still blocking modal cancel/choice overlays.
pub fn has_modal_choice(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    calibrated: (i32, i32),
    standings_retry: bool,
) -> bool {
    let text = ModalText::read(boxes);
    if if standings_retry { text.modal_choice } else { text.choice } {
        return true;
    }
    let at_target = |r: StageRect| (r.x as i32..=(r.x + r.width) as i32).contains(&calibrated.0)
        && (r.y as i32..=(r.y + r.height) as i32).contains(&calibrated.1);
    if !standings_retry && crate::scene::concert_next(frame, mapper, boxes).is_some_and(at_target) {
        return false;
    }
    if let Some(button) = generic_advance(frame, boxes) {
        let r = button.rect_px;
        let same_standings_next = standings_retry && at_target(r);
        return !same_standings_next && has_left_white_pill(frame, mapper, r);
    }
    if standings_retry {
        return false;
    }
    // Both labels can be unreadable even when the calibrated button still matches.
    let (Ok(x), Ok(y)) = (u32::try_from(calibrated.0), u32::try_from(calibrated.1)) else {
        return false;
    };
    let action = StageRect { x, y, width: 1, height: 1 };
    is_green_button(frame, action) && has_left_white_pill(frame, mapper, action)
}

pub fn classify_universal_screen(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) -> Option<UniversalScreenHit> {
    classify_modal_frame(frame, mapper, boxes, |text| classify_dialog(frame, mapper, boxes, text))
}

/// All public modal paths resolve interruptions and operator-owned decisions first.
pub(crate) fn classify_modal_frame(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    classify: impl FnOnce(&ModalText) -> Option<UniversalScreenHit>,
) -> Option<UniversalScreenHit> {
    if frame.width == 0 || frame.height == 0 || (boxes.is_empty() && !mapper.is_full_width_landscape()) {
        return None;
    }
    if let Some(notice) = system_notice(frame, mapper, boxes) {
        return notice.hit(frame, boxes);
    }
    if let Some(tap) = notice::news_page(frame, mapper, boxes) {
        return Some(UniversalScreenHit::SafeDismiss { tap, tag: NEWS_TAG });
    }
    let text = ModalText::read(boxes);
    if mapper.is_full_width_landscape() {
        // "跳过" in the menu of a concert asks once more.
        if !text.protected && text.manual_lines == 0 && any_contains(boxes, 0.85, &["跳过确认"])
            && let Some(tap) = confirm_right(frame, boxes, &["确定"])
        {
            return Some(UniversalScreenHit::SafeAdvance { tap, tag: SKIP_CONFIRM_TAG });
        }
        if text.protected || text.manual_lines != 0 || text.resume || text.choice || text.question {
            return None;
        }
        return crate::screen_fallbacks::detect_concert_skip_modal(frame, mapper, boxes);
    }
    if text.resume {
        return resume::classify(frame, mapper, boxes, &text);
    }
    // Its text may name a reset or an exchange, which would count against a tap below.
    if let Some(tap) = notice::offer_notice(frame, boxes) {
        return Some(UniversalScreenHit::SafeDismiss { tap, tag: PASS_NOTICE_TAG });
    }
    if text.manual_lines != 0 {
        return None;
    }
    if !text.question && let Some(tap) = notice::renewal_notice(frame, mapper, boxes) {
        return Some(UniversalScreenHit::SafeDismiss { tap, tag: PASS_NOTICE_TAG });
    }
    if let Some(receipt) = helpers::login_receipt(frame, mapper, boxes) {
        return Some(receipt);
    }
    classify(&text)
}

fn left_white(frame: &Frame, b: &OcrTextBox, t: &str, labels: &[&str]) -> bool {
    let cy = b.rect_px.y + b.rect_px.height / 2;
    let cx = b.rect_px.x + b.rect_px.width / 2;
    labels.contains(&t) && cx < frame.width * 55 / 100 && cy > frame.height * 50 / 100 && is_white_button(frame, b.rect_px)
}

/// The green answer of a dialog that also shows its white "取消".
fn confirm_right(frame: &Frame, boxes: &[OcrTextBox], ok_labels: &[&str]) -> Option<(i32, i32)> {
    unique_label(boxes, 0.90, |b, t| left_white(frame, b, t, &["取消"]))?;
    boxes
        .iter()
        .filter(|b| {
            let cx = b.rect_px.x + b.rect_px.width / 2;
            b.confident_text(0.90).is_some_and(|t| {
                ok_labels.contains(&t) && cx > frame.width * 45 / 100 && is_green_button(frame, b.rect_px)
            })
        })
        .max_by_key(|b| b.rect_px.y)
        .map(|b| box_center_i32(b.rect_px))
}

pub(crate) fn classify_dialog(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    text: &ModalText,
) -> Option<UniversalScreenHit> {
    let w = frame.width;
    let h = frame.height;
    let left_white = |b: &OcrTextBox, t: &str, labels: &[&str]| left_white(frame, b, t, labels);
    let confirm_right = |ok_labels: &[&str]| confirm_right(frame, boxes, ok_labels);

    // Explicit career finished screen: pick left "前往主页/返回首页" (or left white "关闭" on CN "完成养成/团队编成").
    if any_contains(boxes, 0.85, &["再次养成", "完成养成", "养成完成", "团队编成"])
        && let Some(home_box) = unique_label(boxes, 0.90, |b, t| {
            matches!(t, "返回首页" | "返回主页" | "返回主页面" | "前往主页" | "前往首页")
                && (is_white_button(frame, b.rect_px) || is_green_button(frame, b.rect_px))
        })
        .or_else(|| {
            (any_contains(boxes, 0.85, &["完成养成", "养成完成"])
                && any_contains(boxes, 0.85, &["团队编成", "编入队伍"]))
                .then(|| unique_label(boxes, 0.90, |b, t| left_white(b, t, &["关闭"])))
                .flatten()
        })
    {
        return Some(UniversalScreenHit::ReturnHome {
            tap: box_center_i32(home_box.rect_px),
            tag: 1,
        });
    }

    // Derailment guards: dismiss activity home jumps or trainer follow prompts.
    if any_contains(boxes, 0.85, DERAIL_MARKERS)
        && let Some(cancel_box) = unique_label(boxes, 0.90, |b, t| {
            left_white(b, t, &["取消", "关闭", "否", "以后再说"])
        })
    {
        return Some(UniversalScreenHit::SafeDismiss {
            tap: box_center_i32(cancel_box.rect_px),
            tag: 2,
        });
    }

    if let Some(tap) = factor::choice_notice(frame, mapper, boxes) {
        return Some(UniversalScreenHit::SafeAdvance { tap, tag: FACTOR_CHOICE_TAG });
    }

    if let Some((tap, cancel)) = crate::factor_scan::choice_confirm_buttons(frame, mapper, boxes) {
        return Some(UniversalScreenHit::FactorConfirmAccept { tap, cancel, tag: crate::factor_scan::CHOICE_CONFIRM_TAG });
    }

    if let Some(dialog) = factor::dialog(frame, mapper, boxes) {
        // An ambiguous quote must never fall back to finalization or navigation.
        return dialog.hit();
    }

    // Daily 05:00 reset dialog. It interrupts any page and belongs to none, so it is a
    // notice to dismiss rather than a result page to advance.
    if is_date_change_notice(boxes)
        && let Some(ok_box) = unique_label(boxes, 0.90, |b, t| {
            let cy = b.rect_px.y + b.rect_px.height / 2;
            cy >= h * 55 / 100 && matches!(t, "确定" | "OK") && is_green_button(frame, b.rect_px)
        })
    {
        return Some(UniversalScreenHit::SafeDismiss { tap: box_center_i32(ok_box.rect_px), tag: DATE_CHANGE_TAG });
    }

    // Skip / event shorten confirmation modal.
    if !text.protected && any_contains(boxes, 0.85, &["跳过确认", "事件短缩", "事件缩短", "缩短事件"])
        && let Some(tap) = confirm_right(&["确定", "OK"]).or_else(|| {
            (!any_contains(boxes, 0.85, &["取消"])).then(|| {
                unique_label(boxes, 0.90, |b, t| {
                    b.rect_px.y + b.rect_px.height / 2 >= h * 55 / 100
                        && matches!(t, "确定" | "OK")
                        && is_green_button(frame, b.rect_px)
                })
                .map(|b| box_center_i32(b.rect_px))
            })?
        })
    {
        return Some(UniversalScreenHit::SafeAdvance { tap, tag: SKIP_CONFIRM_TAG });
    }

    // Resting, going out and the infirmary can ask first, summer camp always does.
    // Only their own buttons open a choice that names them. The lobby behind it
    // can still be read below the dialog.
    let body = |words: &[&str]| boxes.iter().any(|b| {
        (h * 20 / 100..h * 64 / 100).contains(&(b.rect_px.y + b.rect_px.height / 2))
            && b.confident_text(0.60).is_some_and(|t| words.iter().any(|w| t.contains(w)))
    });
    if !text.protected && body(&["休息", "外出", "医务室"]) && !body(&["训练", "比赛", "赛事", "参赛"])
        && let Some(tap) = confirm_right(&["确定", "OK"])
    {
        return Some(UniversalScreenHit::SafeAdvance { tap, tag: SUMMER_REST_TAG });
    }

    // The goal race is close and still short of fans. The game offers today's
    // race list, where the race flow reads the deficit and picks the race.
    if !text.protected && any_contains(boxes, 0.85, &["粉丝数未达到目标赛事", "目标粉丝数不足"])
        && let Some(tap) = confirm_right(&["前往赛事"])
    {
        return Some(UniversalScreenHit::SafeAdvance { tap, tag: GOAL_FANS_TAG });
    }
    // The same offer without the first win, or without the places a goal counts. The lobby
    // opens the list itself: it reads the first win, and the goal comes from the trainee.
    if any_contains(boxes, 0.85, &["无法参加目标赛事", "目标达成次数不足"])
        && confirm_right(&["前往赛事"]).is_some()
        && let Some(cancel) = unique_label(boxes, 0.90, |b, t| left_white(b, t, &["取消"]))
    {
        return Some(UniversalScreenHit::SafeDismiss { tap: box_center_i32(cancel.rect_px), tag: GOAL_RACE_TAG });
    }

    // Limited shop open modal: dismiss rather than opening shop.
    if is_limited_shop_notice(boxes)
        && let Some(dismiss_box) =
            unique_label(boxes, 0.90, |b, t| left_white(b, t, &["关闭", "取消"]))
    {
        return Some(UniversalScreenHit::SafeDismiss {
            tap: box_center_i32(dismiss_box.rect_px),
            tag: LIMITED_SHOP_TAG,
        });
    }

    // The completed item summary shares the selection title and item name.
    if let Some(hit) = crate::tp_recovery_result(frame, boxes).and_then(crate::TpRecoveryResult::modal) {
        return Some(hit);
    }

    // 3-step CN Stamina Recovery modal chain (strict drink-only confirm).
    let has_tp_item = any_contains(boxes, 0.80, &["能量饮料", "回复饮料", "活力饮料", "体力药", "回复药", "胡萝卜", "萝卜", "宝石"]);
    let tp_short = any_contains(boxes, 0.85, &["训练值不足"])
        || (any_contains(boxes, 0.85, &["训练值"]) && any_contains(boxes, 0.85, &["还差", "还需", "不足"]));
    if tp_short && !has_tp_item && any_contains(boxes, 0.85, &["回复", "恢复"]) {
        return Some(UniversalScreenHit::StaminaModal { tag: 1 });
    }
    if any_contains(boxes, 0.85, &["回复训练值", "训练值回复", "恢复训练值", "回复TP"]) && has_tp_item {
        return Some(UniversalScreenHit::StaminaModal { tag: 2 });
    }
    if any_contains(boxes, 0.85, &["道具使用", "使用确认", "使用回复"])
        && any_contains(boxes, 0.80, &["能量饮料", "回复饮料", "活力饮料", "体力药", "回复药"])
        && !any_contains(boxes, 0.70, &["胡萝卜", "萝卜", "宝石"])
    {
        return Some(UniversalScreenHit::StaminaModal { tag: 3 });
    }
    if (any_contains(boxes, 0.85, &["道具使用", "使用确认", "使用回复"])
        || (any_contains(boxes, 0.85, &["回复训练值", "训练值回复", "恢复训练值", "回复TP"])
            && any_contains(boxes, 0.90, &["取消"])))
        && any_contains(boxes, 0.80, &["胡萝卜", "萝卜", "宝石"])
        && !any_contains(boxes, 0.80, &["能量饮料", "回复饮料", "活力饮料", "体力药", "回复药"])
    {
        return Some(UniversalScreenHit::StaminaModal { tag: 4 });
    }

    if text.question || text.choice {
        return None;
    }

    if let Some(adv) = generic_advance(frame, boxes) {
        if has_left_white_pill(frame, mapper, adv.rect_px) {
            return None;
        }
        let tap = box_center_i32(adv.rect_px);
        // Only a completed reward summary may advance past currency or item labels.
        if helpers::is_reward_summary(frame, mapper, boxes, adv, text.item_settlement) {
            return Some(UniversalScreenHit::SafeAdvance { tap, tag: REWARD_ADVANCE_TAG });
        }
        if text.protected || text.item_settlement {
            return None;
        }
        if helpers::is_settlement_title_present(boxes)
            || any_contains(boxes, 0.85, &["获得称号", "获得粉丝", "获得奖励", "获得的活动积分", "亲密度", "结果发表"])
        {
            return Some(UniversalScreenHit::SafeAdvance { tap, tag: 14 });
        }
        return (!any_contains(boxes, 0.80, ACTIVE_SCREEN_EXCLUSIONS))
            .then_some(UniversalScreenHit::SafeAdvance { tap, tag: 10 });
    }

    if text.protected || any_contains(boxes, 0.80, ACTIVE_SCREEN_EXCLUSIONS) {
        return None;
    }
    let y_bot = h * 78 / 100;
    // Generic bottom-center TAP / click prompt.
    if let Some(tap_box) = unique_label(boxes, 0.90, |b, t| {
        let cx = b.rect_px.x + b.rect_px.width / 2;
        let cy = b.rect_px.y + b.rect_px.height / 2;
        cx >= w * 25 / 100
            && cx <= w * 75 / 100
            && cy >= y_bot
            && cy <= h * 96 / 100
            && matches!(t, "TAP" | "点击" | "点击继续")
    }) {
        return Some(UniversalScreenHit::SafeAdvance {
            tap: box_center_i32(tap_box.rect_px),
            tag: 11,
        });
    }

    // Generic single white "关闭" button (caller applies 2-frame debounce).
    let has_green_action = boxes.iter().any(|b| {
        b.rect_px.y + b.rect_px.height / 2 >= h * 50 / 100
            && b.confident_text(0.85).is_some_and(|t| !t.is_empty())
            && is_green_button(frame, b.rect_px)
    });
    if !has_green_action
        && let Some(close_box) = unique_label(boxes, 0.90, |b, t| {
            let cy = b.rect_px.y + b.rect_px.height / 2;
            t == "关闭" && cy >= h * 55 / 100 && cy <= h * 96 / 100 && is_white_button(frame, b.rect_px)
        })
    {
        return Some(UniversalScreenHit::SafeClose {
            tap: box_center_i32(close_box.rect_px),
            tag: 20,
        });
    }

    None
}

#[cfg(test)]
#[path = "universal_modal_tests.rs"]
mod tests;
