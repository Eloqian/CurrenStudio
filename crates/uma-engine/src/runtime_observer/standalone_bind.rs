//! Observe story controls and the visible club roster.

use serde::Deserialize;
use uma_core::{AnchorZone, Frame, SceneId, ViewportMapper};
use uma_vision::{
    AnchoredRegion, ButtonSpec, ColorMarker, OcrTextBox,
    ScannedRow, probe_button,
};

mod evidence;
mod roster;
#[cfg(test)]
mod tests;
use super::daily_bind::{join_region_text, probe_point, rect_center};
use crate::parity_ops::ScrollGesture;
use crate::ObservedControls;

#[derive(Debug, Clone, Deserialize)]
pub struct LabeledRosterRowSpec {
    pub key_region: AnchoredRegion,
    pub value_region: AnchoredRegion,
    #[serde(default)]
    pub target_button: Option<ButtonSpec>,
    #[serde(default)]
    pub target_region: Option<AnchoredRegion>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct StandaloneSceneLayout {
    pub club_identity: Option<AnchoredRegion>,
    pub story_navigation: Option<evidence::StoryLayout>,
    // AutoStoryReadFlow
    pub story_complete: Option<ButtonSpec>,
    pub skip_story: Option<ButtonSpec>,
    pub skip_menu_toggle: Option<ButtonSpec>,
    // ClubFanAuditFlow
    pub member_rows: Vec<LabeledRosterRowSpec>,
    pub members_scroll_viewport: Option<AnchoredRegion>,
    pub members_scrollbar: Option<AnchoredRegion>,
}

/// Parses a single fan-count token (`1,234,567`, `1,234,567人`, `12.5万`, `12万粉丝`, etc.).
pub(crate) fn parse_fan_count(raw: &str) -> Option<u64> {
    let mut s = raw.trim();
    if s.is_empty() {
        return None;
    }
    for prefix in ["粉丝数", "粉丝", "ファン数", "ファン", "fans", "Fans", ":", "："] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim_start();
        }
    }
    for suffix in ["粉丝数", "粉丝", "ファン", "fans", "人", "名"] {
        if let Some(rest) = s.strip_suffix(suffix) {
            s = rest.trim_end();
        }
    }
    let is_wan = if let Some(rest) = s.strip_suffix('万').or_else(|| s.strip_suffix('萬')) {
        s = rest.trim_end();
        true
    } else {
        false
    };
    let cleaned: String = s.chars().filter(|c| !matches!(c, ',' | '，' | ' ' | '\u{00a0}')).collect();
    if cleaned.is_empty() {
        return None;
    }
    if is_wan {
        if let Some((int_s, frac_s)) = cleaned.split_once('.') {
            if int_s.is_empty() || frac_s.is_empty() || frac_s.len() > 4
                || !int_s.bytes().all(|b| b.is_ascii_digit())
                || !frac_s.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            let int_v = int_s.parse::<u64>().ok()?;
            let mut frac_v = frac_s.parse::<u64>().ok()?;
            for _ in frac_s.len()..4 {
                frac_v *= 10;
            }
            int_v.checked_mul(10_000)?.checked_add(frac_v)
        } else if cleaned.bytes().all(|b| b.is_ascii_digit()) {
            cleaned.parse::<u64>().ok()?.checked_mul(10_000)
        } else {
            None
        }
    } else if cleaned.bytes().all(|b| b.is_ascii_digit()) {
        cleaned.parse::<u64>().ok()
    } else {
        None
    }
}

/// Parses a combined `"<member name><fans>"` club-member OCR row without relying on a single space.
pub(crate) fn parse_member_fans_row(raw: &str) -> Option<(String, u64)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Prefer splitting at the rightmost whitespace boundary so names ending in digits
    // (e.g. "玩家1 500" or "Player2 1,234,567人") stay intact.
    if let Some((left, right)) = trimmed.rsplit_once(char::is_whitespace) {
        let name = left.trim();
        if !name.is_empty() && let Some(fans) = parse_fan_count(right) {
            return Some((name.to_owned(), fans));
        }
    }
    // Also handle two-token trailing unit like "Alice 12.5 万".
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    if parts.len() >= 3 {
        let combined = format!("{}{}", parts[parts.len() - 2], parts[parts.len() - 1]);
        if let Some(fans) = parse_fan_count(&combined) {
            let name = parts[..parts.len() - 2].join(" ");
            if !name.is_empty() {
                return Some((name, fans));
            }
        }
    }
    // Fallback for spaceless OCR such as "无空格名1,234,567人" or "赛马娘12.5万".
    let mut body = trimmed;
    for suffix in ["粉丝数", "粉丝", "ファン", "fans", "人", "名"] {
        if let Some(rest) = body.strip_suffix(suffix) {
            body = rest.trim_end();
        }
    }
    let num_end = body.len();
    let num_body = body.strip_suffix('万').or_else(|| body.strip_suffix('萬')).unwrap_or(body);
    let mut split_at = num_body.len();
    for (idx, ch) in num_body.char_indices().rev() {
        if ch.is_ascii_digit() || matches!(ch, ',' | '，' | '.') {
            split_at = idx;
        } else {
            break;
        }
    }
    if split_at == 0 || split_at == num_body.len() {
        return None;
    }
    let name = trimmed[..split_at].trim_end_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '：')).trim();
    let fans = parse_fan_count(&body[split_at..num_end])?;
    (!name.is_empty()).then(|| (name.to_owned(), fans))
}

pub(super) struct StandaloneBindCtx<'a> {
    pub scene: SceneId,
    pub layout: Option<&'a StandaloneSceneLayout>,
    pub end_of_roster: Option<&'a ButtonSpec>,
    pub expected_legacy_rows: usize,
    pub scanned_rows: &'a [ScannedRow],
    pub frame: &'a Frame,
    pub mapper: &'a ViewportMapper,
    pub boxes: &'a [OcrTextBox],
    pub confidence: f32,
}

pub(super) fn populate_standalone(ctx: &StandaloneBindCtx<'_>, controls: &mut ObservedControls) {
    let (frame, mapper, boxes, conf) = (ctx.frame, ctx.mapper, ctx.boxes, ctx.confidence);
    evidence::bind(ctx, controls);
    let out = &mut controls.standalone;

    if let Some(st) = ctx.layout && ctx.scene == SceneId::StoryReader {
            out.story_complete = st.story_complete.as_ref().is_some_and(|s| probe_button(frame, mapper, s, boxes, conf).is_some());
            out.skip_story = st.skip_story.as_ref().and_then(|s| probe_point(frame, mapper, s, boxes, conf));
    }

    if ctx.scene == SceneId::StoryReader {
        if !out.story_complete {
            let done_hdr = boxes.iter().any(|b| {
                b.confident_text(0.85).is_some_and(|t| {
                    t.contains("剧情完成") || t.contains("故事完成") || t.contains("章节完成") || t.contains("已读完")
                })
            });
            let close_btn = boxes.iter().filter(|b| {
                b.confident_text(0.88).is_some_and(|t| matches!(t, "关闭" | "确定" | "OK"))
            }).count() == 1;
            out.story_complete = done_hdr && close_btn;
        }
        if out.skip_story.is_none() {
            let bot = (AnchoredRegion { corners: [0.55, 0.84, 0.99, 0.99], zone: AnchorZone::Bottom }).pixels(mapper);
            let side = (AnchoredRegion { corners: [0.80, 0.55, 0.99, 0.72], zone: AnchorZone::Bottom }).pixels(mapper);
            let mut hits = boxes.iter().filter(|b| (bot.is_some_and(|r| b.centered_in(r)) || side.is_some_and(|r| b.centered_in(r))) && b.confident_text(0.88).is_some_and(|t| matches!(t, "跳过" | "跳过剧情" | "Skip")));
            if let Some(hit) = hits.next() && hits.next().is_none() {
                out.skip_story = Some(rect_center(hit.rect_px));
            } else if let Some(toggle) = ctx.layout.and_then(|s| s.skip_menu_toggle.as_ref()) {
                let menu_col = (AnchoredRegion { corners: [0.80, 0.55, 0.99, 0.92], zone: AnchorZone::Bottom }).pixels(mapper);
                let menu_open = menu_col.is_some_and(|r| boxes.iter().any(|b| b.centered_in(r) && b.confident_text(0.88).is_some_and(|t| matches!(t, "记录" | "旋转屏幕" | "标记"))));
                if !menu_open { out.skip_story = probe_point(frame, mapper, toggle, boxes, conf); }
            }
        }
    }

    if ctx.scene == SceneId::ClubMembers {
        roster::club(ctx, out);
    }
}
