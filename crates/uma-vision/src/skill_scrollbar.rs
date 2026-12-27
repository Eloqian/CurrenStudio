//! Normalized multi-resolution scrollbar thumb probe for scrollable UI lists.

use serde::{Deserialize, Serialize};
use uma_core::{AnchorZone, Frame, ViewportMapper};

use crate::AnchoredRegion;

pub(crate) const DEFAULT_SKILL_SCROLLBAR_REGION: AnchoredRegion = AnchoredRegion {
    corners: [0.966, 0.370, 0.979, 0.792],
    zone: AnchorZone::Scale,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ObservedScrollbar {
    pub has_bar: bool,
    pub at_top: bool,
    pub at_bottom: bool,
    pub thumb_y_norm: Option<f32>,
}

/// Positive evidence from the scrollbar gutter. Only NoBar denotes a short list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScrollbarState {
    Bar { at_top: bool, at_bottom: bool },
    NoBar,
    #[default]
    Unknown,
}

impl ObservedScrollbar {
    /// Preserve the four-field wire format. Legacy observers may report only
    /// one proven edge, without a thumb position or an explicit has_bar flag.
    pub fn effective_state(&self) -> ScrollbarState {
        match (self.has_bar, self.at_top, self.at_bottom) {
            (false, true, true) => ScrollbarState::NoBar,
            (false, false, false) => ScrollbarState::Unknown,
            (_, at_top, at_bottom) => ScrollbarState::Bar { at_top, at_bottom },
        }
    }
}

fn rgb_i16(rgb: [f32; 3]) -> [i16; 3] {
    [
        rgb[0].round() as i16,
        rgb[1].round() as i16,
        rgb[2].round() as i16,
    ]
}

fn is_thumb_px([r, g, b]: [i16; 3]) -> bool {
    (r - 123).abs() <= 32
        && (g - 121).abs() <= 32
        && (b - 140).abs() <= 35
        && b >= g
        && r < 165
        && g < 165
}

fn is_track_px([r, g, b]: [i16; 3]) -> bool {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    (185..=226).contains(&r)
        && (185..=226).contains(&g)
        && (185..=226).contains(&b)
        && max - min <= 14
}

pub fn probe_skill_scrollbar(
    frame: &Frame,
    mapper: &ViewportMapper,
    region: Option<AnchoredRegion>,
) -> ObservedScrollbar {
    let Some(crop) = region.unwrap_or(DEFAULT_SKILL_SCROLLBAR_REGION).crop(frame, mapper) else {
        return ObservedScrollbar::default();
    };
    let rect = crop.rect();
    if rect.width == 0 || rect.height < 8 {
        return ObservedScrollbar::default();
    }
    let x0 = if rect.width > 2 { rect.width / 4 } else { 0 };
    let x1 = if rect.width > 2 {
        (rect.width * 3 / 4).max(x0 + 1).min(rect.width)
    } else {
        rect.width
    };
    let sample_w = (x1 - x0) as usize;
    // A single coarse step could hide an entire piece of rail below the
    // thumb. Measure the endpoint in device pixels, including rounded caps.
    let edge = (rect.height / 160).max(1);

    // A missing thumb alone proves nothing. Require a continuous, bright
    // neutral gutter with no track, thumb fragments or occluding content.
    let mut clear_gutter = true;
    let mut sampled_rows = 0usize;
    let mut track_rows = 0usize;
    let mut thumb_rows = 0usize;
    let mut first_thumb_y: Option<u32> = None;
    let mut last_thumb_y: Option<u32> = None;
    let mut first_track_y = None;
    let mut last_track_y = None;

    for dy in 0..rect.height {
        sampled_rows += 1;
        let mut thumb_hits = 0usize;
        let mut track_hits = 0usize;
        for dx in x0..x1 {
            let px = rgb_i16(crop.rgb(dx, dy));
            let [r, g, b] = px;
            let min = r.min(g).min(b);
            clear_gutter &= min > 226 && r.max(g).max(b) - min <= 14;
            if is_thumb_px(px) {
                thumb_hits += 1;
            } else if is_track_px(px) {
                track_hits += 1;
            }
        }
        if thumb_hits * 4 >= sample_w {
            thumb_rows += 1;
            first_thumb_y.get_or_insert(dy);
            last_thumb_y = Some(dy);
        } else if track_hits * 4 >= sample_w {
            track_rows += 1;
            first_track_y.get_or_insert(dy);
            last_track_y = Some(dy);
        }
    }

    let (Some(first_y), Some(last_y)) = (first_thumb_y, last_thumb_y) else {
        return ObservedScrollbar {
            at_top: clear_gutter,
            at_bottom: clear_gutter,
            ..Default::default()
        };
    };
    // Separate fragments cannot stand in for one thumb spanning both ends.
    let contiguous = (last_y - first_y) as usize + 1 == thumb_rows;
    if thumb_rows < (sampled_rows / 128).max(2) || !contiguous || track_rows + thumb_rows < sampled_rows / 4 {
        return ObservedScrollbar::default();
    }

    let span = rect.height.saturating_sub(1).max(1) as f32;
    let top_frac = first_y as f32 / span;
    let bot_frac = last_y as f32 / span;
    let mid_frac = ((first_y + last_y) as f32 * 0.5) / span;
    ObservedScrollbar {
        has_bar: true,
        // A short thumb can be one full skill row from the end within 3.5%.
        // Visible rail beyond the rounded edge rules out that endpoint.
        at_top: top_frac <= 0.035 && first_track_y.is_none_or(|y| first_y <= y + edge),
        at_bottom: bot_frac >= 0.965 && last_track_y.is_none_or(|y| y <= last_y + edge),
        thumb_y_norm: Some(mid_frac.clamp(0.0, 1.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use uma_core::PixelFormat;

    fn paint_scrollbar_frame(w: u32, h: u32, thumb_band: Option<(f64, f64)>) -> (Frame, ViewportMapper) {
        let mut buf = vec![240u8; (w * h * 4) as usize];
        let mapper = ViewportMapper::from_size(w, h).unwrap();
        if let Some((t0, t1)) = thumb_band {
            let paint = |buf: &mut [u8], corners: [f64; 4], rgba: [u8; 4]| {
                let rect = AnchoredRegion { corners, zone: AnchorZone::Scale }
                    .pixels(&mapper)
                    .unwrap();
                for y in rect.y..rect.y + rect.height {
                    for x in rect.x..rect.x + rect.width {
                        let i = ((y * w + x) * 4) as usize;
                        buf[i..i + 4].copy_from_slice(&rgba);
                    }
                }
            };
            paint(&mut buf, [0.970, 0.373, 0.975, 0.788], [208, 208, 208, 255]);
            if t1 > t0 {
                paint(&mut buf, [0.970, t0, 0.975, t1], [123, 121, 140, 255]);
            }
        }
        let frame = Frame {
            frame_id: 1,
            width: w,
            height: h,
            format: PixelFormat::Rgba8,
            captured_at_ms: 0,
            bytes: Arc::from(buf),
        };
        (frame, mapper)
    }

    #[test]
    fn weak_occluded_and_missing_thumbs_are_unknown() {
        assert_eq!(ObservedScrollbar::default().effective_state(), ScrollbarState::Unknown);
        for band in [(0.50, 0.50), (0.50, 0.501)] {
            let (f, m) = paint_scrollbar_frame(720, 1280, Some(band));
            let bar = probe_skill_scrollbar(&f, &m, None);
            assert_eq!(bar.effective_state(), ScrollbarState::Unknown);
            assert!(!bar.at_top && !bar.at_bottom);
        }
        let (mut f, m) = paint_scrollbar_frame(720, 1280, None);
        Arc::make_mut(&mut f.bytes).fill(32);
        assert_eq!(probe_skill_scrollbar(&f, &m, None).effective_state(), ScrollbarState::Unknown);
    }

    #[test]
    fn probes_top_mid_bottom_and_absent_scrollbar_across_resolutions() {
        for (w, h) in [(720, 1280), (1080, 1920), (2160, 3840)] {
            let (top_f, top_m) = paint_scrollbar_frame(w, h, Some((0.375, 0.420)));
            let top = probe_skill_scrollbar(&top_f, &top_m, None);
            assert!(top.has_bar && top.at_top && !top.at_bottom, "{w}x{h} top: {top:?}");
            assert!(top.thumb_y_norm.is_some_and(|y| y < 0.15));

            let (mid_f, mid_m) = paint_scrollbar_frame(w, h, Some((0.520, 0.565)));
            let mid = probe_skill_scrollbar(&mid_f, &mid_m, None);
            assert!(mid.has_bar && !mid.at_top && !mid.at_bottom, "{w}x{h} mid: {mid:?}");
            assert!(mid.thumb_y_norm.is_some_and(|y| (0.30..=0.55).contains(&y)));

            let (bot_f, bot_m) = paint_scrollbar_frame(w, h, Some((0.745, 0.788)));
            let bot = probe_skill_scrollbar(&bot_f, &bot_m, None);
            assert!(bot.has_bar && !bot.at_top && bot.at_bottom, "{w}x{h} bot: {bot:?}");
            assert!(bot.thumb_y_norm.is_some_and(|y| y > 0.85));

            for near in [(0.383, 0.415), (0.75, 0.78)] {
                let (f, m) = paint_scrollbar_frame(w, h, Some(near));
                let bar = probe_skill_scrollbar(&f, &m, None);
                assert!(bar.has_bar && !bar.at_top && !bar.at_bottom, "{w}x{h}: {bar:?}");
            }

            let (short_f, short_m) = paint_scrollbar_frame(w, h, None);
            let short = probe_skill_scrollbar(&short_f, &short_m, None);
            assert_eq!(short.effective_state(), ScrollbarState::NoBar);
            assert!(!short.has_bar && short.at_top && short.at_bottom && short.thumb_y_norm.is_none());
        }
    }
}
