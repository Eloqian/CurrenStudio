//! Pure-vision PrepLegacy binder: native filter modal (`显示设置 → 筛选`), roster picker, and summary.
//!
//! All coordinates go through `ViewportMapper` (`AnchorZone::Scale`). Unverified buttons never
//! fall back to unconditional blind tap coordinates, and unread star/factor counts stay `None`.

use uma_core::{
    AnchorZone, Frame, LegacyBlueStat, LegacyFavoriteMark, LegacyRedAptitude, LegacyStarFloor,
    StageRect, ViewportMapper,
};
use uma_vision::{
    AnchoredRegion, CardSignatureIndex, OcrTextBox, is_disabled_green_button, is_green_button, is_white_button,
};

use crate::ObservedControls;
use crate::scenarios::prep_legacy_filter::LegacyFilterModalGeometry as Geo;
use crate::scenarios::{
    LegacyFilterModalObservation, LegacyFilterSection, LegacyFilterTab, LegacyList,
    LegacyToggleControl, ScenarioContext,
};

mod helpers;
mod grid;

const FLOOR_LIST: [LegacyStarFloor; 3] = [
    LegacyStarFloor::Any,
    LegacyStarFloor::AtLeast2,
    LegacyStarFloor::Only3,
];

use crate::vision_prep::has_any;

fn scale_rect(mapper: &ViewportMapper, corners: [f64; 4]) -> Option<StageRect> {
    AnchoredRegion { corners, zone: AnchorZone::Scale }.pixels(mapper)
}

fn in_scale(b: &OcrTextBox, mapper: &ViewportMapper, corners: [f64; 4]) -> bool {
    scale_rect(mapper, corners).is_some_and(|r| b.centered_in(r))
}

fn center(b: &OcrTextBox) -> (i32, i32) {
    crate::vision_prep::rect_center(b.rect_px)
}

fn scale_hsv_ratios(frame: &Frame, mapper: &ViewportMapper, corners: [f64; 4]) -> (f32, f32) {
    let Some(rect) = scale_rect(mapper, corners) else { return (0.0, 0.0) };
    uma_vision::card_matcher::marker_ratios(frame, rect, |c| (
        (65.0..=125.0).contains(&c.h_deg) && c.s >= 0.45 && c.v >= 0.65,
        c.v >= 0.86 && c.s <= 0.14,
    ))
}

fn probe_toggle(frame: &Frame, mapper: &ViewportMapper, norm: (f64, f64)) -> LegacyToggleControl {
    let pt = Geo::to_point(mapper, norm.0, norm.1);
    let x0 = (norm.0 - 0.025).clamp(0.0, 0.99);
    let y0 = (norm.1 - 0.015).clamp(0.0, 0.99);
    let x1 = (norm.0 + 0.025).clamp(x0 + 0.005, 1.0);
    let y1 = (norm.1 + 0.015).clamp(y0 + 0.005, 1.0);
    let (green, _) = scale_hsv_ratios(frame, mapper, [x0, y0, x1, y1]);
    LegacyToggleControl { checked: green >= 0.18, target: pt }
}

fn find_scale_btn(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    labels: &[&str],
    corners: [f64; 4],
    green_only: bool,
) -> Option<(i32, i32)> {
    boxes
        .iter()
        .filter(|b| {
            in_scale(b, mapper, corners)
                && b.confident_text(0.82).is_some_and(|t| labels.iter().any(|l| t.contains(l)))
                && (is_green_button(frame, b.rect_px)
                    || (!green_only && is_white_button(frame, b.rect_px)))
        })
        .min_by_key(|b| b.rect_px.y)
        .map(center)
}

/// Parses the full contiguous multi-digit `u8` count following any prefix key (returns `None` on miss/overflow).
pub(crate) fn parse_prefixed_count(text: &str, keys: &[&str]) -> Option<u8> {
    for k in keys {
        if let Some(rest) = text.split(k).nth(1) {
            let gap = rest.trim_start_matches(|c: char| {
                c.is_whitespace() || matches!(c, ':' | '：' | '×' | 'x' | 'X' | '+' | '＋' | '★' | '☆' | '·' | '-')
            });
            let digits: String = gap.chars().take_while(char::is_ascii_digit).collect();
            if !digits.is_empty() {
                return digits.parse::<u8>().ok();
            }
        }
    }
    None
}

fn bind_filter_modal(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    active_list: Option<LegacyList>,
    unique_open: bool,
    desired: Option<u32>,
    index: Option<&CardSignatureIndex>,
) -> LegacyFilterModalObservation {
    if unique_open {
        return grid::unique_picker(frame, mapper, boxes, active_list, desired, index);
    }
    let filter_g = scale_hsv_ratios(frame, mapper, [
        Geo::FILTER_TAB_NORM.0 - 0.06, Geo::FILTER_TAB_NORM.1 - 0.02,
        Geo::FILTER_TAB_NORM.0 + 0.06, Geo::FILTER_TAB_NORM.1 + 0.02,
    ]).0;
    let sort_x = 1.0 - Geo::FILTER_TAB_NORM.0;
    let sort_g = scale_hsv_ratios(frame, mapper, [
        sort_x - 0.06, Geo::FILTER_TAB_NORM.1 - 0.02,
        sort_x + 0.06, Geo::FILTER_TAB_NORM.1 + 0.02,
    ]).0;
    let active_tab = match (filter_g >= 0.18, sort_g >= 0.18) {
        (true, false) => Some(LegacyFilterTab::Filter),
        (false, true) => Some(LegacyFilterTab::Sort),
        _ => None,
    };

    let visible_section = if has_any(boxes, 0.80, &["蓝因子", "基础能力", "适应性", "红因子"]) {
        Some(LegacyFilterSection::TopFactors)
    } else if has_any(boxes, 0.80, &["固有", "代表", "技能因子"]) {
        Some(LegacyFilterSection::MiddleUnique)
    } else if has_any(boxes, 0.80, &["收藏", "星标", "标记", "胡萝卜标记"]) {
        Some(LegacyFilterSection::BottomFavorites)
    } else {
        None
    };

    let mut obs = LegacyFilterModalObservation {
        active_tab,
        active_list,
        visible_section,
        filter_tab_button: find_scale_btn(frame, mapper, boxes, &["筛选"], [0.45, 0.06, 0.95, 0.18], false),
        reset_button: find_scale_btn(frame, mapper, boxes, &["重置", "初始化"], [0.45, 0.72, 0.95, 0.90], false),
        confirm_button: find_scale_btn(frame, mapper, boxes, &["确定", "决定"], [0.48, 0.82, 0.96, 0.98], true),
        scroll_down: Some(Geo::swipe(mapper, Geo::SCROLL_DOWN_FROM, Geo::SCROLL_DOWN_TO)),
        scroll_up: Some(Geo::swipe(mapper, Geo::SCROLL_UP_FROM, Geo::SCROLL_UP_TO)),
        ..Default::default()
    };

    match visible_section {
        Some(LegacyFilterSection::TopFactors) => {
            for s in LegacyBlueStat::ALL {
                obs.blue_stats[s.index()] = Some(probe_toggle(frame, mapper, Geo::blue_stat_norm(s)));
            }
            for (i, fl) in FLOOR_LIST.into_iter().enumerate() {
                obs.blue_stars[i] = Some(probe_toggle(frame, mapper, Geo::blue_star_norm(fl)));
                obs.red_stars[i] = Some(probe_toggle(frame, mapper, Geo::red_star_norm(fl)));
            }
            obs.blue_include_ancestors = Some(probe_toggle(frame, mapper, Geo::blue_ancestors_norm()));
            for apt in LegacyRedAptitude::ALL {
                obs.red_aptitudes[apt.index()] = Some(probe_toggle(frame, mapper, Geo::red_aptitude_norm(apt)));
            }
            obs.red_include_ancestors = Some(probe_toggle(frame, mapper, Geo::red_ancestors_norm()));
        }
        Some(LegacyFilterSection::MiddleUnique) => {
            obs.unique_selected_trainee_id = grid::unique_summary(frame, mapper, index);
            obs.unique_picker_button = find_scale_btn(frame, mapper, boxes, &["选择", "更改", "变更", "未设定", "固有"], [0.55, 0.30, 0.96, 0.42], false);
            for (i, fl) in FLOOR_LIST.into_iter().enumerate() {
                obs.unique_stars[i] = Some(probe_toggle(frame, mapper, Geo::unique_star_norm(fl)));
            }
            obs.unique_include_ancestors = Some(probe_toggle(frame, mapper, Geo::unique_ancestors_norm()));
        }
        Some(LegacyFilterSection::BottomFavorites) => {
            for mk in LegacyFavoriteMark::ALL {
                obs.favorite_marks[mk.grid_index()] = Some(probe_toggle(frame, mapper, Geo::favorite_mark_norm(mk)));
            }
        }
        None => {}
    }
    obs
}

/// `shown` keeps the list whose filter is open. The filter covers the tabs that say which one it is.
pub(crate) fn bind_prep_legacy(
    ctx: &mut ScenarioContext<'_>,
    frame: &Frame,
    mapper: &ViewportMapper,
    controls: &ObservedControls,
    shown: &mut Option<LegacyList>,
    trainee_index: Option<&CardSignatureIndex>,
) {
    ctx.prep.run_id = Some(ctx.game.identity.run_id.clone());
    ctx.prep.frame_id = frame.frame_id;
    let boxes = &controls.prep_ocr_boxes;
    let Some(stage) = scale_rect(mapper, [0.0, 0.0, 1.0, 1.0]) else {
        return;
    };
    let unique_open = boxes.iter().any(|b| {
        in_scale(b, mapper, [0.05, 0.02, 0.95, 0.20]) && b.confident_text(0.85).is_some_and(|t| {
            (t.contains("选择") && t.contains("固有")) || matches!(t, "选择优俊少女" | "优俊少女选择")
        })
    });
    let summary_markers = has_any(boxes, 0.85, &["自动选择", "因子一览", "第1人", "第2人"]);
    let modal_open = unique_open
        || boxes.iter().any(|b| in_scale(b, mapper, [0.0, 0.0, 1.0, 0.1]) && b.confident_text(0.85) == Some("显示设置"))
        || (has_any(boxes, 0.85, &["筛选"]) && has_any(boxes, 0.85, &["排序"]))
        || (!summary_markers
            && has_any(boxes, 0.85, &["重置"])
            && boxes.iter().any(|b| {
                b.confident_text(0.85).is_some_and(|t| {
                    ["蓝因子", "基础能力", "红因子", "固有", "星标", "收藏"]
                        .iter()
                        .any(|k| t.contains(k))
                        || t == "适应性"
                })
            }));
    if modal_open {
        let filter = match *shown {
            Some(LegacyList::Friend) => &ctx.config.prep.legacy_friend_filter,
            _ => &ctx.config.prep.legacy_self_filter,
        };
        ctx.prep.legacy_filter_modal = Some(bind_filter_modal(
            frame, mapper, boxes, *shown, unique_open, filter.unique_trainee_id, trainee_index,
        ));
        return;
    }

    ctx.prep.legacy_filter_button = find_scale_btn(frame, mapper, boxes, &["显示设置", "筛选"], [0.48, 0.08, 0.96, 0.90], false);
    // The title is shared by the two-card summary and the picker. Only the picker has the tabs.
    let tabs = [("我的", 0.04, 0.50), ("好友", 0.50, 0.96)].map(|(label, left, right)| {
        boxes.iter().find(|b| {
            in_scale(b, mapper, [left, 0.47, right, 0.56])
                && b.confident_text(0.85).is_some_and(|t| t.starts_with(label))
        })
    });
    if tabs.iter().any(Option::is_some) {
        let obs = &mut ctx.prep;
        obs.guest_allowance = helpers::guest_allowance(boxes);
        obs.legacy_tabs = tabs.map(|tab| {
            let b = tab?;
            (is_green_button(frame, b.rect_px) || is_white_button(frame, b.rect_px)).then(|| center(b))
        });
        obs.legacy_list = match tabs.map(|tab| tab.is_some_and(|b| is_green_button(frame, b.rect_px))) {
            [true, false] => Some(LegacyList::Own),
            [false, true] => Some(LegacyList::Friend),
            _ => None,
        };
        *shown = obs.legacy_list.or(*shown);
        obs.legacy_decide = find_scale_btn(frame, mapper, boxes, &["决定", "确定"], [0.45, 0.82, 0.96, 0.98], true);
        obs.legacy_back = find_scale_btn(frame, mapper, boxes, &["返回"], [0.0, 0.80, 0.30, 0.98], false);
        grid::bind_roster(obs, frame, mapper, boxes);
        return;
    }
    helpers::bind_summary(ctx, frame, mapper, controls, stage);
}

#[cfg(test)]
mod tests;
