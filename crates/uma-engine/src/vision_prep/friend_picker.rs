//! CN support list and six-card deck summary. Coordinates are normalized to the playfield.

use super::{
    ObservedControls, ScenarioContext, bracketed_title, checkbox_hsv_ratios, rect_center,
    strip_norm, summary_button,
};
use crate::scenarios::{FriendSupport, ListSwipe, ordered_borrow_targets};
use uma_brain::{CatalogCard, GameCatalog};
use uma_core::viewport::{CANONICAL_HEIGHT, CANONICAL_WIDTH};
use uma_core::{AnchorZone, Frame, ViewportMapper};
use uma_vision::{
    AnchoredRegion, ButtonSpec, CardSignatureIndex, HsvRange, OcrTextBox,
    card_matcher::{match_portrait, portrait_signature}, daily_cn::DailyPage, is_green_button, is_white_button, probe_button,
};

mod filter;
mod preset;
#[cfg(test)]
mod tests;

fn region(corners: [f64; 4]) -> AnchoredRegion {
    AnchoredRegion {
        corners,
        zone: AnchorZone::Scale,
    }
}

fn point(mapper: &ViewportMapper, x: f64, y: f64) -> (i32, i32) {
    mapper.to_device(
        x * f64::from(CANONICAL_WIDTH),
        y * f64::from(CANONICAL_HEIGHT),
        AnchorZone::Scale,
    )
}

fn labels<'a>(
    mapper: &ViewportMapper,
    boxes: &'a [OcrTextBox],
    bounds: [f64; 4],
) -> impl Iterator<Item = &'a OcrTextBox> {
    let area = region(bounds).pixels(mapper);
    boxes
        .iter()
        .filter(move |b| area.is_some_and(|r| b.centered_in(r)))
}

fn unambiguous<T: Copy + Eq>(mut hits: impl Iterator<Item = T>) -> Option<T> {
    let first = hits.next()?;
    hits.all(|v| v == first).then_some(first)
}

fn friend_badge<'a>(hits: impl Iterator<Item = &'a OcrTextBox>) -> Option<bool> {
    unambiguous(hits.filter_map(|b| match b.confident_text(0.85)? {
        "已关注" | "关注" | "好友" => Some(true),
        "未关注" | "非好友" => Some(false),
        _ => None,
    }))
}

fn level_badge(t: &str) -> Option<bool> {
    if t.contains("未满破") {
        return Some(false);
    }
    if t.contains("满破") || t.contains("50/50") {
        return Some(true);
    }
    let lower = t.to_ascii_lowercase();
    let level = lower
        .strip_prefix("等级")
        .or_else(|| lower.strip_prefix("lv"))?
        .trim_start_matches(['.', ' ', '：', ':'])
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse::<u8>()
        .ok()?;
    Some(level == 50)
}

// Calibrated to CN 4K friend support rows (273x364 inner 3:4 art; [0.10,0.14,0.90,0.72] signature crop).
const ROW_PITCH: f64 = 0.1366;
const BADGE_OFFSET: f64 = 0.0413;

fn portrait(cy: f64) -> AnchoredRegion {
    region([0.0712, cy - 0.0341, 0.1723, cy + 0.0209])
}

fn diamonds(frame: &Frame, mapper: &ViewportMapper, cy: f64) -> Option<bool> {
    let y = cy + BADGE_OFFSET;
    let probe = |x: f64| {
        let [w, h] = [f64::from(CANONICAL_WIDTH), f64::from(CANONICAL_HEIGHT)];
        let hsv = uma_vision::sample_region_mean_rgb(
            frame,
            mapper,
            (
                (x - 0.0025) * w,
                (y - 0.002) * h,
                (x + 0.0025) * w,
                (y + 0.002) * h,
            ),
            AnchorZone::Scale,
        )?
        .to_hsv();
        if hsv.s <= 0.15 && (0.45..=0.82).contains(&hsv.v) {
            return Some(false);
        }
        let bright = hsv.v >= 0.70 && hsv.s >= 0.38;
        let diamond = (165.0..=205.0).contains(&hsv.h_deg) || (35.0..=55.0).contains(&hsv.h_deg);
        (bright && diamond).then_some(true)
    };
    // Check all four cores and the gaps between them. A solid accent strip isn't a limit break.
    for i in 0..4 {
        let x = 0.0671 + f64::from(i) * 0.0157;
        if !probe(x)? {
            return Some(false);
        }
        if i != 3 && probe(x + 0.0078) == Some(true) {
            return None;
        }
    }
    Some(true)
}

fn text_id(text: &str, targets: &[&CatalogCard], catalog: Option<&GameCatalog>) -> Option<u32> {
    let discovered;
    let cards = if targets.is_empty() {
        discovered = catalog?.search_support_cards(bracketed_title(text)?, 2);
        &discovered
    } else {
        targets
    };
    let norm = strip_norm(text);
    unambiguous(cards.iter().filter_map(|card| {
        let name = strip_norm(&card.name);
        (!name.is_empty()
            && norm.contains(&name)
            && card
                .character_name
                .as_deref()
                .is_none_or(|n| text.contains(n)))
        .then_some(card.id)
    }))
}

fn row_centers(
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    targets: &[&CatalogCard],
) -> Vec<f64> {
    let mut anchors = Vec::new();
    for b in labels(mapper, boxes, [0.04, 0.17, 0.62, 0.83]) {
        let Some(t) = b.confident_text(0.80) else {
            continue;
        };
        let (x, y) = rect_center(b.rect_px);
        let (x, y) = mapper.to_canonical(f64::from(x), f64::from(y), AnchorZone::Scale);
        let cy = y / f64::from(CANONICAL_HEIGHT);
        if x < 0.20 * f64::from(CANONICAL_WIDTH) {
            if level_badge(t).is_some() {
                anchors.push(cy - BADGE_OFFSET);
            }
        } else if t.contains(['[', '［', '【', ']', '］', '】']) {
            anchors.push(cy);
        } else if targets.iter().any(|c| {
            c.character_name
                .as_deref()
                .is_some_and(|n| !n.is_empty() && t.contains(n))
        }) {
            anchors.push(cy - 0.022);
        }
    }
    anchors.retain(|&cy| (0.19..=0.78).contains(&cy));
    anchors.sort_by(f64::total_cmp);
    anchors.dedup_by(|a, b| (*a - *b).abs() < ROW_PITCH / 2.0);
    anchors
}

/// A swipe can stop between nominal rows. Each contiguous run of four
/// bright diamonds supplies an independent portrait anchor.
fn supplement_centers(centers: &mut Vec<f64>, frame: &Frame, mapper: &ViewportMapper) {
    const STEP: f64 = 0.002;
    let highlights: Vec<_> = (0..)
        .map(|i| 0.19 + f64::from(i) * STEP)
        .take_while(|&cy| cy <= 0.78)
        .filter(|&cy| diamonds(frame, mapper, cy) == Some(true))
        .collect();
    for run in highlights.chunk_by(|a, b| b - a < STEP * 1.5) {
        let center = (run[0] + run[run.len() - 1]) * 0.5;
        if let Some(y) = centers
            .iter_mut()
            .find(|y| (**y - center).abs() < ROW_PITCH / 2.0)
        {
            *y = center;
        } else {
            centers.push(center);
        }
    }
    for row in 0..5 {
        let cy = 0.2307 + f64::from(row) * ROW_PITCH;
        if !centers.iter().any(|&y| (y - cy).abs() < ROW_PITCH / 2.0) {
            centers.push(cy);
        }
    }
    centers.sort_by(f64::total_cmp);
}

fn bind_rows(
    ctx: &mut ScenarioContext<'_>,
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    catalog: Option<&GameCatalog>,
    index: Option<&CardSignatureIndex>,
) {
    let prep = &mut ctx.prep;
    prep.friend_picker_scroll = Some(ListSwipe {
        from: point(mapper, 0.5, 0.74),
        to: point(mapper, 0.5, 0.26),
        duration_ms: 450,
    });
    let refresh_icon = ButtonSpec {
        region: region([0.8657, 0.7633, 0.9458, 0.8083]),
        background: HsvRange {
            hue_deg: [0.0, 360.0],
            saturation: [0.0, 0.25],
            value: [0.70, 1.0],
        },
        min_coverage: 0.45,
        min_contrast: 0.20,
        expected_label: None,
    };
    prep.friend_picker_refresh = labels(mapper, boxes, [0.45, 0.08, 0.98, 0.98])
        .find(|b| {
            matches!(
                b.confident_text(0.85),
                Some("刷新列表" | "刷新" | "更新列表")
            ) && (is_white_button(frame, b.rect_px) || is_green_button(frame, b.rect_px))
        })
        .map(|b| rect_center(b.rect_px))
        .or_else(|| {
            probe_button(frame, mapper, &refresh_icon, &[], 0.85)
                .map(|hit| rect_center(hit.bounds_px))
        });
    let ids = ordered_borrow_targets(&ctx.config.prep);
    let targets: Vec<_> = ids
        .iter()
        .filter_map(|&id| catalog?.support_card_by_id(id))
        .collect();
    prep.borrow_filter_wanted = filter::wanted(ids.len(), &targets);
    prep.borrow_filter_button = filter::button(frame, mapper, boxes);
    let mut centers = row_centers(mapper, boxes, &targets);
    // An entirely unreadable title/level must not hide an identifiable portrait.
    if index.is_some() {
        supplement_centers(&mut centers, frame, mapper);
    }
    let mut keys = Vec::new();
    let mut last = None;
    for cy in centers {
        let visible = |left, right| labels(mapper, boxes, [left, cy - 0.06, right, cy + 0.06]);
        let text: String = visible(0.04, 0.94)
            .filter_map(|b| b.confident_text(0.80))
            .collect();
        let art = index
            .and_then(|i| match_portrait(frame, mapper, portrait(cy), i))
            .map(|(id, _)| id);
        let title = text_id(&text, &targets, catalog);
        if art.is_none() && title.is_none() && !text.contains(['[', '［', '【', ']', '］', '】'])
        {
            continue;
        }
        let card_id = unambiguous(art.into_iter().chain(title));
        let badge = visible(0.04, 0.6).filter_map(|b| level_badge(b.confident_text(0.80)?));
        let mlb = unambiguous(badge.chain(diamonds(frame, mapper, cy))) == Some(true);
        let selected = visible(0.04, 0.94)
            .any(|b| matches!(b.confident_text(0.85), Some("已选择" | "已选中" | "选中")))
            || [0.035, 0.935].into_iter().all(|x| {
                region([x, cy - 0.025, x + 0.01, cy + 0.025])
                    .pixels(mapper)
                    .is_some_and(|r| checkbox_hsv_ratios(frame, r).0 > 0.5)
            });
        keys.push(format!("{card_id:?}/{}", strip_norm(&text)));
        last = Some(cy);
        prep.observed_friend_supports.push(FriendSupport {
            card_id,
            mlb,
            is_friend: friend_badge(visible(0.70, 0.94)) == Some(true),
            already_in_deck: ["编成中", "已编成", "同名", "不可选择"]
                .iter()
                .any(|s| text.contains(s)),
            target: point(mapper, 0.45, cy),
            selected,
        });
    }
    // While the list loads there are neither rows nor the message.
    let nobody = keys.is_empty() && labels(mapper, boxes, [0.10, 0.35, 0.90, 0.60])
        .any(|b| b.confident_text(0.85).is_some_and(|t| t.contains("无符合筛选条件")));
    prep.friend_picker_page_sig = (nobody || !keys.is_empty()).then(|| keys.join("|"));
    // An empty place below the last row is the end of the list.
    let ends = last.map(|cy| cy + ROW_PITCH).is_some_and(|next| {
        next <= 0.78 && portrait_signature(frame, mapper, portrait(next)).is_none()
    });
    if nobody || ends {
        prep.friend_picker_scroll = None;
    }
    prep.observed_friend_supports.sort_by_key(|s| {
        std::cmp::Reverse((
            s.card_id.is_some(),
            !s.already_in_deck,
            s.mlb,
            s.is_friend,
        ))
    });
    prep.confirm_button = summary_button(frame, mapper, boxes, &["确定", "决定", "确认"]);
    if ids.is_empty() && !prep.observed_friend_supports.iter().any(|s| s.selected) {
        prep.confirm_button = prep
            .observed_friend_supports
            .iter()
            .find(|s| !s.already_in_deck)
            .map(|s| s.target);
    }
}

pub(super) fn bind(
    ctx: &mut ScenarioContext<'_>,
    frame: &Frame,
    mapper: &ViewportMapper,
    controls: &ObservedControls,
    catalog: Option<&GameCatalog>,
    support_index: Option<&CardSignatureIndex>,
) {
    let boxes = &controls.prep_ocr_boxes;
    let preserve = ctx.config.prep.preserve_current_parents_and_deck;
    let prep = &mut ctx.prep;
    prep.friend_picker_open = labels(mapper, boxes, [0.0, 0.0, 1.0, 0.16]).any(|b| {
        matches!(
            b.confident_text(0.85),
            Some("选择好友协助卡" | "选择协助卡" | "协助卡选择" | "选择好友")
        )
    });
    if let Some(page) = filter::page(frame, mapper, boxes) {
        let ids = ordered_borrow_targets(&ctx.config.prep);
        let targets: Vec<_> = ids.iter().filter_map(|&id| catalog?.support_card_by_id(id)).collect();
        prep.borrow_filter_wanted = filter::wanted(ids.len(), &targets);
        prep.borrow_filter = Some(page);
        return;
    }
    if prep.friend_picker_open {
        bind_rows(ctx, frame, mapper, boxes, catalog, support_index);
        return;
    }
    prep.home_button = DailyPage { frame, mapper, boxes }.home();
    if let Some(slots) = &controls.deck_slots {
        let card_at = |i: usize| slots[i].card_id.filter(|_| slots[i].slot == i);
        prep.observed_borrow_card_id = card_at(5);
        prep.borrow_duplicate = card_at(5).is_some_and(|id| (0..5).any(|i| card_at(i) == Some(id)));
        prep.observed_borrow_mlb = slots[5].limit_break.map(|lb| lb >= 4);
    }
    prep.observed_borrow_is_friend = friend_badge(labels(mapper, boxes, [0.662, 0.43, 0.93, 0.65]));
    let white = region([0.68, 0.44, 0.90, 0.58])
        .pixels(mapper)
        .is_some_and(|r| checkbox_hsv_ratios(frame, r).1 >= 0.70);
    let plus = region([0.75, 0.49, 0.83, 0.54])
        .pixels(mapper)
        .is_some_and(|r| checkbox_hsv_ratios(frame, r).0 >= 0.08);
    prep.friend_slot_empty = white && plus;
    let read = controls.deck_slots.as_ref().is_some_and(|slots| slots.iter().any(|slot| slot.card_id.is_some()));
    if read || prep.friend_slot_empty || prep.observed_borrow_is_friend.is_some() || controls.continue_button.is_some() {
        prep.friend_slot_button = Some(point(mapper, 0.793, 0.515));
    }
    if preserve {
        prep.confirm_button = summary_button(
            frame,
            mapper,
            boxes,
            &["开始养成！", "开始养成!", "开始养成"],
        );
        return;
    }
    preset::bind(ctx, frame, mapper, boxes);
    let prep = &mut ctx.prep;
    prep.confirm_button = controls.continue_button;
}
