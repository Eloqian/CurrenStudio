//! Structural classifiers: fast career-bar/choice probes, modal OCR, and fallback scene rules.

use uma_core::{AnchorZone, Frame, SceneId, StageRect, ViewportMapper};

pub use crate::modal_prescreen::has_home_bottom_modal_button;
pub use crate::universal_modal::has_protected_modal_text;
use crate::universal_modal::{ModalText, any_contains, classify_modal_frame, system_notice, unique_label as unique_match};
use crate::color_probe::{HsvRange, hsv, samples};
use crate::{AnchoredRegion, HsvColor, OcrTextBox, UniversalScreenHit, is_green_button, is_white_button};

mod finished;
pub use finished::finished_stats;
mod prep_headers;
pub use prep_headers::classify_prep_header_ocr;

const HSV_SAMPLES: f32 = 512.0;

const CHOICE_BANDS: [[f64; 2]; 5] = [
    [0.268, 0.332],
    [0.355, 0.419],
    [0.443, 0.507],
    [0.530, 0.594],
    [0.618, 0.682],
];

fn rect_center(r: StageRect) -> (i32, i32) {
    (
        r.x.saturating_add(r.width / 2) as i32,
        r.y.saturating_add(r.height / 2) as i32,
    )
}

fn cov(frame: &Frame, mapper: &ViewportMapper, corners: [f64; 4], zone: AnchorZone, range: HsvRange) -> Option<f32> {
    let crop = AnchoredRegion { corners, zone }.crop(frame, mapper)?;
    let hits = samples(&crop).filter(|&rgb| range.contains(hsv(rgb))).count();
    Some(hits as f32 / HSV_SAMPLES)
}

fn is_saturated_choice_carrot(c: HsvColor) -> bool {
    c.s >= 0.40
        && c.v >= 0.58
        && ((28.0..=135.0).contains(&c.h_deg) || (180.0..=360.0).contains(&c.h_deg))
}

fn is_green_choice_carrot(c: HsvColor) -> bool {
    (65.0..=135.0).contains(&c.h_deg) && c.s >= 0.40 && c.v >= 0.58
}

/// The log button at the bottom is dimmed while a dialogue or result plays.
fn career_bar_is_lit(frame: &Frame, mapper: &ViewportMapper) -> bool {
    let white = HsvRange { hue_deg: [0.0, 360.0], saturation: [0.0, 0.10], value: [0.90, 1.0] };
    cov(frame, mapper, [0.803, 0.974, 0.812, 0.982], AnchorZone::Bottom, white).is_some_and(|c| c >= 0.8)
}

/// The large orange disc that starts the inheritance, over a dimmed log button.
/// Its lettering is artwork and glows, so only the plain lower part is compared.
pub fn inheritance_button(frame: &Frame, mapper: &ViewportMapper) -> Option<(i32, i32)> {
    const ORANGE: HsvRange = HsvRange { hue_deg: [18.0, 45.0], saturation: [0.60, 1.0], value: [0.80, 1.0] };
    const DIMMED: HsvRange = HsvRange { hue_deg: [0.0, 360.0], saturation: [0.0, 0.10], value: [0.56, 0.72] };
    let filled = |corners, range, min| cov(frame, mapper, corners, AnchorZone::Bottom, range).is_some_and(|c| c >= min);
    if !filled([0.431, 0.852, 0.569, 0.878], ORANGE, 0.9) || !filled([0.803, 0.974, 0.812, 0.982], DIMMED, 0.8) {
        return None;
    }
    // The disc ends inside the page. An orange floor goes on beside it.
    if [[0.28, 0.852, 0.34, 0.878], [0.66, 0.852, 0.72, 0.878]].into_iter().any(|side| filled(side, ORANGE, 0.5)) {
        return None;
    }
    let disc = AnchoredRegion { corners: [0.365, 0.79, 0.635, 0.855], zone: AnchorZone::Bottom };
    disc.pixels(mapper).map(rect_center)
}

/// Zero-OCR `事件` detector matching the bottom career bar plus left-column choice carrots.
pub fn probe_fast_scene(frame: &Frame, mapper: &ViewportMapper) -> Option<(SceneId, u16)> {
    let chrome = crate::chrome::probe_chrome(frame, mapper);
    fast_scene_with_chrome(frame, mapper, &chrome)
}

pub fn fast_scene_with_chrome(
    frame: &Frame, mapper: &ViewportMapper, chrome: &crate::chrome::ChromeFacts,
) -> Option<(SceneId, u16)> {
    if inheritance_button(frame, mapper).is_some() {
        return Some((SceneId::Inheritance, 0xF6C0));
    }
    chrome.clear_career_bar()?.skip?;
    probe_event_choice_span(frame, mapper).map(|_| (SceneId::EventChoice, 0xF670))
}

/// A bottom-aligned list starts at its only green marker. Any other matched
/// row above it or missing row below it makes the ordinals ambiguous.
pub fn probe_event_choice_span(frame: &Frame, mapper: &ViewportMapper) -> Option<std::ops::Range<usize>> {
    const PILL_WHITE: HsvRange = HsvRange { hue_deg: [0.0, 360.0], saturation: [0.0, 0.16], value: [0.88, 1.0] };
    let mut start = None;
    for (idx, [y0, y1]) in CHOICE_BANDS.into_iter().enumerate() {
        let pill_w = cov(frame, mapper, [0.25, y0 + 0.010, 0.85, y1 - 0.010], AnchorZone::Scale, PILL_WHITE)?;
        if pill_w < 0.55 {
            if start.is_some() { return None; }
            continue;
        }
        // Keep the bottom-left selection bracket of race cards outside the marker.
        let carrot_crop = AnchoredRegion { corners: [0.056, y0 + 0.012, 0.095, y1 - 0.021], zone: AnchorZone::Scale }.crop(frame, mapper)?;
        let (mut sat_hits, mut green_hits, mut vivid_hits) = (0usize, 0usize, 0usize);
        for rgb in samples(&carrot_crop) {
            let c = hsv(rgb);
            sat_hits += usize::from(is_saturated_choice_carrot(c));
            green_hits += usize::from(is_green_choice_carrot(c));
            vivid_hits += usize::from(c.s >= 0.40 && c.v >= 0.58);
        }
        let sat_cov = sat_hits as f32 / HSV_SAMPLES;
        let green_cov = green_hits as f32 / HSV_SAMPLES;
        let matched = sat_cov >= 0.08;
        // The marker is one colour. The bracket of a selected race card is as
        // green, but it frames a red goal ribbon.
        let green = green_cov >= 0.08 && green_hits * 2 > vivid_hits;
        match (start, matched, green) {
            (None, false, false) => {}
            (Some(_), true, false) => {
                // The dimmed scene shows between two answers. Race cards lie on a white list.
                let gap = [0.25, CHOICE_BANDS[idx - 1][1] + 0.004, 0.85, y0 - 0.004];
                if cov(frame, mapper, gap, AnchorZone::Scale, PILL_WHITE)? >= 0.5 { return None; }
            }
            (None, true, true) => start = Some(idx),
            _ => return None,
        }
    }
    Some(start?..CHOICE_BANDS.len())
}

fn any_in_region(boxes: &[OcrTextBox], mapper: &ViewportMapper, corners: [f64; 4], zone: AnchorZone, min_conf: f32, needles: &[&str]) -> bool {
    let Some(r) = (AnchoredRegion { corners, zone }).pixels(mapper) else {
        return false;
    };
    boxes.iter().any(|b| {
        b.centered_in(r)
            && b.confident_text(min_conf)
                .is_some_and(|t| needles.iter().any(|n| t.contains(n)))
    })
}

/// Only the career title authorizes completion. A cart summary may be partially unreadable.
pub fn is_career_completion(mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> bool {
    let Some(title) = (AnchoredRegion {
        corners: [0.10, 0.0, 0.90, 0.42], zone: AnchorZone::Scale,
    }).pixels(mapper) else { return false };
    boxes.iter().any(|b| b.centered_in(title) && b.confident_text(0.90) == Some("养成结束确认"))
        && !any_contains(boxes, 0.0, &["技能获取", "获得技能", "个技能", "消耗", "合计", "购买"])
}

/// The CN abandon-skills prompt ends the career. Never accept a checkout as completion.
pub fn is_abandon_skills_completion_modal(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> bool {
    let Some(body) = (AnchoredRegion {
        corners: [0.10, 0.35, 0.90, 0.60], zone: AnchorZone::Scale,
    }).pixels(mapper) else { return false };
    let (mut abandon, mut cancel, mut ok) = (false, None, None);
    for b in boxes {
        let text = b.text.split_whitespace().collect::<String>();
        if ["技能获取", "消耗", "购买", "合计", "技能点数", "→", "->"].iter().any(|s| text.contains(s)) {
            return false;
        }
        if b.confident_text(0.90).is_none() { continue; }
        match text.as_str() {
            "取消" if cancel.replace(b.rect_px).is_some() => return false,
            "确定" if ok.replace(b.rect_px).is_some() => return false,
            s if s.contains("放弃获得技能") && b.centered_in(body) => abandon = true,
            _ => {}
        }
    }
    let lower = |r: StageRect| r.y + r.height / 2 >= frame.height * 55 / 100;
    abandon && cancel.zip(ok).is_some_and(|(l, r)| l.x < r.x && l.y.abs_diff(r.y) <= l.height.max(r.height)
        && lower(l) && lower(r) && is_white_button(frame, l) && is_green_button(frame, r))
}

/// Scene recognition and control binding must resolve overlapping modal evidence identically.
pub fn classify_modal_ocr(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<UniversalScreenHit> {
    use UniversalScreenHit as U;
    if let Some(tap) = crate::universal_modal::guide_page(frame, mapper, boxes) {
        return Some(U::SafeDismiss { tap, tag: crate::universal_modal::GUIDE_PAGE_TAG });
    }
    classify_modal_frame(frame, mapper, boxes, |text| {
        // Its texts name factors, a choice and an end, which other dialogs do too.
        if crate::factor_order_dialog(frame, mapper, boxes).is_some() {
            return None;
        }
        match crate::universal_modal::classify_dialog(frame, mapper, boxes, text) {
            hit @ Some(U::FactorConfirmAccept { .. } | U::FactorConfirmReroll { .. } | U::StaminaModal { .. } | U::SafeDismiss { tag: 23, .. }
                | U::SafeAdvance {
                    tag: crate::universal_modal::REWARD_ADVANCE_TAG | crate::universal_modal::FACTOR_CHOICE_TAG
                        | crate::universal_modal::SUMMER_REST_TAG, ..
                }) => hit,
            other => structural_dialog(frame, mapper, boxes, text).or_else(||
                other.filter(|hit| !matches!(hit, U::SafeAdvance { .. } | U::SafeClose { .. }) || !text.protected)),
        }
    })
}

/// The page of the trainee that a career has just kept.
pub fn is_postrun_veteran_details(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> bool {
    matches!(classify_modal_ocr(frame, mapper, boxes), Some(UniversalScreenHit::SafeDismiss { tag: 21, .. }))
}

pub fn classify_structural_modal_ocr(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) -> Option<UniversalScreenHit> {
    classify_modal_frame(frame, mapper, boxes, |text| structural_dialog(frame, mapper, boxes, text))
}

fn structural_dialog(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    text: &ModalText,
) -> Option<UniversalScreenHit> {
    let (w, h) = (frame.width, frame.height);

    // 1. Veteran Summary (`结算赛马娘详情`): the tab strip can mention "继承".
    let has_green_lower = boxes.iter().any(|b| {
        b.rect_px.y + b.rect_px.height / 2 >= h * 50 / 100
            && b.confident_text(0.85).is_some()
            && is_green_button(frame, b.rect_px)
    });
    if !has_green_lower
        && any_contains(boxes, 0.85, &["养成信息"])
        && any_contains(boxes, 0.85, &["因子", "技能"])
        && let Some(close_box) = unique_match(boxes, 0.90, |b, t| {
            b.rect_px.y + b.rect_px.height / 2 >= h * 84 / 100 && t == "关闭" && is_white_button(frame, b.rect_px)
        })
    {
        return Some(UniversalScreenHit::SafeDismiss { tap: rect_center(close_box.rect_px), tag: 21 });
    }

    // 2. Stamina Step 3 drink-use confirm (can share "回复训练值" title with Step 2; disambiguated by left white "取消").
    let has_left_white_cancel = boxes.iter().any(|b| {
        let (cx, cy) = (b.rect_px.x + b.rect_px.width / 2, b.rect_px.y + b.rect_px.height / 2);
        cx < w * 55 / 100
            && cy > h * 50 / 100
            && b.confident_text(0.90) == Some("取消")
            && is_white_button(frame, b.rect_px)
    });
    if has_left_white_cancel
        && any_contains(boxes, 0.85, &["回复训练值", "训练值回复", "恢复训练值", "回复TP", "道具使用", "使用确认", "使用回复"])
        && any_contains(boxes, 0.80, &["能量饮料", "回复饮料", "活力饮料", "体力药", "回复药"])
        && !any_contains(boxes, 0.70, &["胡萝卜", "萝卜", "宝石"])
    {
        return Some(UniversalScreenHit::StaminaModal { tag: 3 });
    }
    if let Some(hit) = crate::tp_recovery_result(frame, boxes).and_then(crate::TpRecoveryResult::modal) {
        return Some(hit);
    }

    // The control binder refuses the button of a page that asks or costs something.
    let lower_green = |labels: &[&str]| -> Option<(i32, i32)> {
        if text.protected || text.question { return None; }
        unique_match(boxes, 0.90, |b, t| {
            b.rect_px.y + b.rect_px.height / 2 >= h * 55 / 100
                && labels.contains(&t)
                && is_green_button(frame, b.rect_px)
        })
        .map(|b| rect_center(b.rect_px))
    };

    // 3. Data download confirm.
    if let Some(tap) = crate::universal_modal::download_question(frame, mapper, boxes) {
        return Some(UniversalScreenHit::SafeAdvance { tap, tag: crate::universal_modal::DOWNLOAD_TAG });
    }

    // 4. Don't show again notice (`今后不再弹出` / `今后不再提示`): tick checkbox first if unchecked.
    if any_contains(boxes, 0.85, &["今后不再弹出", "不再弹出该提示", "不再显示", "今后不再提示", "以后不再提示"])
        && let Some(ok_tap) = lower_green(&["确定", "关闭", "OK"])
    {
        let tap = crate::screen_fallbacks::find_unchecked_dont_show_box(frame, mapper, boxes)
            .unwrap_or(ok_tap);
        return Some(UniversalScreenHit::SafeAdvance { tap, tag: 17 });
    }

    // 5. Auto-select / Friend borrow count modal (`确认自动选择` / `借用次数`, zero carrots).
    if any_contains(boxes, 0.85, &["自动选择", "借用次数", "租借次数"])
        && let Some(tap) = lower_green(&["确定", "OK"])
    {
        return Some(UniversalScreenHit::SafeAdvance { tap, tag: 18 });
    }

    // The character-story receipt has a single white 前往主页 instead of 关闭.
    if !has_green_lower && !text.protected && !text.item_settlement && !text.choice && !text.question
        && let Some(tap) = crate::universal_modal::story_home(frame, mapper, boxes)
    {
        return Some(UniversalScreenHit::SafeDismiss { tap, tag: 24 });
    }
    // 6. Reward-claim / story-unlock receipt modal (`领取成功` / `活动剧情解锁` with sole bottom white `"关闭"`);
    // bypasses `ACTIVE_SCREEN_EXCLUSIONS` because reward rows/titles can contain exclusion words like `"闹钟"` / `"训练"`.
    if !has_green_lower
        && !text.choice && !text.question
        && !any_contains(boxes, 0.80, &["开始养成", "当前技能点数", "重新获得因子", "确定因子"])
        && any_in_region(
            boxes,
            mapper,
            [0.20, 0.0, 0.80, 0.35],
            uma_core::AnchorZone::Top,
            0.85,
            &["领取成功", "领取完毕", "获得奖励", "奖励获取", "活动剧情解锁", "剧情解锁", "解锁角色剧情"],
        )
        && any_contains(
            boxes,
            0.85,
            &["已获得以上奖励", "领取数", "已领取", "获得报酬", "现可解锁活动剧情", "现可观看", "已解锁"],
        )
        && let Some(close_box) = unique_match(boxes, 0.90, |b, t| {
            let cy = b.rect_px.y + b.rect_px.height / 2;
            cy >= h * 55 / 100 && cy <= h * 97 / 100 && t == "关闭" && is_white_button(frame, b.rect_px)
        })
    {
        return Some(UniversalScreenHit::SafeDismiss {
            tap: rect_center(close_box.rect_px),
            tag: 24,
        });
    }

    // 7. Concert / Winning Live skip prompt (`跳过演唱会` / `演出跳过` / `闪耀舞台`).
    if text.protected { return None; }
    crate::screen_fallbacks::detect_concert_skip_modal(frame, mapper, boxes)
}

/// Controls detected on the CN career menu modal (`菜单`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CareerMenuModal {
    pub return_home: (i32, i32),
    pub formation: Option<(i32, i32)>,
    pub close: (i32, i32),
}

/// Detects the in-career pause menu (`≡` -> `菜单`) with green return-home and white close buttons.
pub fn probe_career_menu_modal(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) -> Option<CareerMenuModal> {
    if frame.width == 0 || frame.height == 0 || boxes.is_empty() || system_notice(frame, mapper, boxes).is_some() {
        return None;
    }
    if !any_in_region(boxes, mapper, [0.25, 0.18, 0.75, 0.34], AnchorZone::Scale, 0.85, &["菜单"]) {
        return None;
    }
    if !any_contains(boxes, 0.85, &["放弃", "放弃养成"])
        || !any_contains(boxes, 0.85, &["编成信息", "选项", "帮助·术语集"])
    {
        return None;
    }
    let return_box = unique_match(boxes, 0.90, |b, t| {
        matches!(t, "保存并退出" | "返回主页" | "返回主页面" | "返回首页")
            && !t.contains("放弃")
            && !t.contains("标题")
            && is_green_button(frame, b.rect_px)
    })?;
    let close_box = unique_match(boxes, 0.90, |b, t| {
        b.rect_px.y + b.rect_px.height / 2 >= frame.height * 60 / 100
            && t == "关闭"
            && is_white_button(frame, b.rect_px)
    })?;
    Some(CareerMenuModal {
        return_home: rect_center(return_box.rect_px),
        formation: unique_match(boxes, 0.90, |b, t| {
            let (cx, cy) = rect_center(b.rect_px);
            t == "编成信息"
                && (cx as u32) < frame.width * 50 / 100
                && (frame.height * 47 / 100..=frame.height * 62 / 100).contains(&(cy as u32))
                && is_white_button(frame, b.rect_px)
        }).map(|b| rect_center(b.rect_px)),
        close: rect_center(close_box.rect_px),
    })
}

/// Structural OCR fallback for full career/post-career screens when template crops miss.
pub fn classify_career_screen_ocr(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) -> Option<(SceneId, u16)> {
    if frame.width == 0 || frame.height == 0 || boxes.is_empty() {
        return None;
    }
    let h = frame.height;
    let in_lower_white = |labels: &[&str]| {
        boxes.iter().any(|b| {
            b.rect_px.y + b.rect_px.height / 2 >= h * 55 / 100
                && b.confident_text(0.85).is_some_and(|t| labels.contains(&t))
                && is_white_button(frame, b.rect_px)
        })
    };
    let in_lower_green = |labels: &[&str]| {
        boxes.iter().any(|b| {
            b.rect_px.y + b.rect_px.height / 2 >= h * 55 / 100
                && b.confident_text(0.85).is_some_and(|t| labels.contains(&t))
                && is_green_button(frame, b.rect_px)
        })
    };

    // 2. Post-career Skill Hub / Skill Shop / Skill Modals.
    if is_career_completion(mapper, boxes) {
        return Some((SceneId::SkillPurchase, 0xF694));
    }
    if is_abandon_skills_completion_modal(frame, mapper, boxes) {
        return Some((SceneId::SkillPurchase, 0xF693));
    }
    // The exclamation mark of the pink button is drawn slanted and often lost.
    if any_in_region(boxes, mapper, [0.52, 0.80, 0.92, 0.88], AnchorZone::Bottom, 0.85, &["养成结束"])
        && any_in_region(boxes, mapper, [0.10, 0.79, 0.48, 0.88], AnchorZone::Bottom, 0.85, &["技能"])
    {
        return Some((SceneId::SkillPurchase, 0xF690));
    }
    if any_contains(boxes, 0.85, &["当前技能点数"]) && any_contains(boxes, 0.85, &["确认", "返回"]) {
        return Some((SceneId::SkillPurchase, 0xF691));
    }
    if any_in_region(
        boxes,
        mapper,
        [0.30, 0.0, 0.70, 0.42],
        AnchorZone::Scale,
        0.85,
        &["技能获取确认", "技能已获取", "获得技能"],
    ) {
        return Some((SceneId::SkillPurchase, 0xF692));
    }

    // 3. FactorResult (`因子获取` / `重新获得因子` / `选择因子`).
    if any_in_region(
        boxes,
        mapper,
        [0.05, 0.0, 0.95, 0.14],
        AnchorZone::Top,
        0.85,
        &["因子获取", "重新获得因子", "选择因子"],
    ) && !any_contains(boxes, 0.85, &["取消"])
        && any_in_region(
            boxes,
            mapper,
            [0.05, 0.78, 0.95, 0.98],
            AnchorZone::Bottom,
            0.85,
            &["确定因子", "重新获得因子", "继续"],
        )
    {
        return Some((SceneId::FactorResult, 0xF6A0));
    }

    // The representative exchange replaces both the training and rest buttons.
    // 4. CultivationLobby (including GM Finals Turn 77/78 `女神杯比赛上场` variants).
    if any_in_region(boxes, mapper, [0.04, 0.74, 0.96, 0.93], AnchorZone::Bottom, 0.85, &["技能"])
        && (any_contains(boxes, 0.85, &["训练"])
            || (any_contains(boxes, 0.85, &["赛事", "比赛"]) && any_contains(boxes, 0.85, &["休息", "知识表", "比赛日"])))
        && !any_contains(boxes, 0.80, &["失败率", "赛事一览", "养成结束！"])
        && career_bar_is_lit(frame, mapper)
    {
        return Some((SceneId::CultivationLobby, 0xF6B0));
    }

    // 5. Inheritance (`因子继承` mid-run prompt).
    if any_in_region(boxes, mapper, [0.25, 0.72, 0.75, 0.96], AnchorZone::Bottom, 0.90, &["因子继承"]) {
        return Some((SceneId::Inheritance, 0xF6C0));
    }

    // 6. AlarmPrompt (`重新挑战` / `购买闹钟` modal; handles free-banner, 2-line footer, and carrot-prompt variants).
    if any_in_region(boxes, mapper, [0.18, 0.18, 0.82, 0.32], AnchorZone::Scale, 0.85, &["重新挑战", "购买闹钟", "闹钟不足"])
        && (any_contains(boxes, 0.85, &["闹钟", "重新挑战次数"]) || in_lower_green(&["重新挑战"]))
        && (in_lower_white(&["取消", "放弃"]) || in_lower_green(&["重新挑战", "确定", "购买"]))
    {
        return Some((SceneId::AlarmPrompt, 0xF6D0));
    }

    // 7. Home hub with dynamic trainee speech bubble or seasonal banners.
    let bottom_nav_count = ["强化编成", "剧情", "赛事", "招募"]
        .into_iter()
        .filter(|lbl| any_in_region(boxes, mapper, [0.0, 0.92, 1.0, 1.0], AnchorZone::Bottom, 0.90, &[lbl]))
        .count();
    if bottom_nav_count >= 2
        && any_in_region(boxes, mapper, [0.35, 0.92, 0.65, 1.0], AnchorZone::Bottom, 0.85, &["主页"])
        && any_in_region(boxes, mapper, [0.50, 0.78, 0.98, 0.92], AnchorZone::Bottom, 0.90, &["养成"])
        && !in_lower_white(&["关闭", "取消", "返回", "返 回"])
        && !in_lower_green(&["确定", "OK", "继续", "开始养成"])
    {
        return Some((SceneId::Home, 0xF6E0));
    }

    // 8. CraneGame mini-game (`抓娃娃` / `长按` + `玩偶`/`剩余`).
    if crate::screen_fallbacks::detect_crane_game_ocr(frame, mapper, boxes) {
        return Some((SceneId::CraneGame, 0xF720));
    }

    None
}

#[cfg(test)]
#[path = "structural_screen_tests.rs"]
mod tests;
