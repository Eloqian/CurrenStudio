//! Pure-Rust pixel strip correlation for list scroll displacement, boundary detection, and reverse feedback.

use crate::{AnchoredRegion, region::Crop};
use serde::{Deserialize, Serialize};
use uma_core::{Frame, ViewportMapper};

const COLS: usize = 24;
const MIN_STD_DEV: f64 = 2.0;
const MIN_AMBIGUITY_MARGIN: f32 = 0.02;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ScrollTrackConfig {
    pub strip: AnchoredRegion,
    pub min_correlation: f32,
    pub max_shift_ratio: f32,
    pub boundary_px: u32,
}

impl ScrollTrackConfig {
    pub fn new(strip: AnchoredRegion) -> Self {
        Self {
            strip,
            min_correlation: 0.90,
            max_shift_ratio: 0.75,
            boundary_px: 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PixelScrollDelta {
    /// Positive when list content moves up (scrolled forward/down); negative on reverse scroll.
    pub dy_px: i32,
    pub dy_norm: f32,
    pub correlation: f32,
    pub at_boundary: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScrollFeedback {
    pub actual_dy_px: i32,
    pub residual_px: i32,
    pub correction_swipe_dy_px: i32,
    pub reached: bool,
    pub blocked_at_boundary: bool,
}

fn strip_luma_rows(crop: &Crop<'_>) -> Vec<[f32; COLS]> {
    let h = crop.rect().height as usize;
    (0..h)
        .map(|y| {
            std::array::from_fn(|x| {
                let [r, g, b] = crop.sample(x, y, COLS, h);
                0.299 * r + 0.587 * g + 0.114 * b
            })
        })
        .collect()
}

fn ncc_at_shift(prev: &[[f32; COLS]], curr: &[[f32; COLS]], dy: i32, min_ov: usize) -> Option<f32> {
    let h = prev.len();
    let abs_dy = dy.unsigned_abs() as usize;
    if abs_dy >= h {
        return None;
    }
    let ov_h = h - abs_dy;
    if ov_h < min_ov {
        return None;
    }
    let (p_start, c_start) = if dy >= 0 { (abs_dy, 0) } else { (0, abs_dy) };

    let mut sum_p = 0.0f64;
    let mut sum_c = 0.0f64;
    let mut sum_pp = 0.0f64;
    let mut sum_cc = 0.0f64;
    let mut sum_pc = 0.0f64;
    for row in 0..ov_h {
        let p = &prev[p_start + row];
        let c = &curr[c_start + row];
        for col in 0..COLS {
            let pv = f64::from(p[col]);
            let cv = f64::from(c[col]);
            sum_p += pv;
            sum_c += cv;
            sum_pp += pv * pv;
            sum_cc += cv * cv;
            sum_pc += pv * cv;
        }
    }

    let n = (ov_h * COLS) as f64;
    let var_p = sum_pp - (sum_p * sum_p) / n;
    let var_c = sum_cc - (sum_c * sum_c) / n;
    if (var_p / n) < MIN_STD_DEV * MIN_STD_DEV || (var_c / n) < MIN_STD_DEV * MIN_STD_DEV {
        return None;
    }
    let denom = (var_p * var_c).sqrt();
    if denom <= 1e-9 {
        return None;
    }
    Some(((sum_pc - (sum_p * sum_c) / n) / denom) as f32)
}

/// Measures actual pixel scroll shift between two same-viewport frames inside `config.strip`.
pub fn measure_strip_scroll(
    previous: &Frame,
    current: &Frame,
    mapper: &ViewportMapper,
    config: &ScrollTrackConfig,
) -> Option<PixelScrollDelta> {
    if !config.min_correlation.is_finite()
        || !(0.0..=1.0).contains(&config.min_correlation)
        || !config.max_shift_ratio.is_finite()
        || !(0.05..=0.95).contains(&config.max_shift_ratio)
        || mapper.stage.height == 0
    {
        return None;
    }
    if (previous.width, previous.height) != (current.width, current.height) {
        return None;
    }
    let prev_crop = config.strip.crop(previous, mapper)?;
    let curr_crop = config.strip.crop(current, mapper)?;
    if prev_crop.rect() != curr_crop.rect()
        || prev_crop.rect().width < 8
        || prev_crop.rect().height < 16
    {
        return None;
    }

    let prev_rows = strip_luma_rows(&prev_crop);
    let curr_rows = strip_luma_rows(&curr_crop);
    let h = prev_rows.len();
    let min_ov = (h / 4).max(8);
    let max_possible = (h - min_ov) as i32;
    let max_shift = ((h as f32) * config.max_shift_ratio)
        .round()
        .clamp(1.0, max_possible as f32) as i32;
    let step = ((h as i32) / 240).max(1);

    let mut coarse = Vec::new();
    let mut best_coarse: Option<(i32, f32)> = None;
    let mut dy = -max_shift;
    while dy <= max_shift {
        if let Some(corr) = ncc_at_shift(&prev_rows, &curr_rows, dy, min_ov) {
            coarse.push((dy, corr));
            if best_coarse.is_none_or(|(_, best)| corr > best) {
                best_coarse = Some((dy, corr));
            }
        }
        dy += step;
    }
    let (coarse_dy, _) = best_coarse?;

    let fine_lo = (coarse_dy - step).max(-max_shift);
    let fine_hi = (coarse_dy + step).min(max_shift);
    let mut best: Option<(i32, f32)> = None;
    for candidate in fine_lo..=fine_hi {
        if let Some(corr) = ncc_at_shift(&prev_rows, &curr_rows, candidate, min_ov)
            && best.is_none_or(|(_, b)| corr > b)
        {
            best = Some((candidate, corr));
        }
    }
    let (best_dy, best_corr) = best?;
    if best_corr < config.min_correlation {
        return None;
    }

    let exclusion = (4 * step).max(6);
    if coarse
        .iter()
        .any(|&(s, corr)| (s - best_dy).abs() > exclusion && corr >= best_corr - MIN_AMBIGUITY_MARGIN)
    {
        return None;
    }

    Some(PixelScrollDelta {
        dy_px: best_dy,
        dy_norm: (best_dy as f32) / (mapper.stage.height as f32),
        correlation: best_corr,
        at_boundary: best_dy.unsigned_abs() <= config.boundary_px,
    })
}

/// Converts a target displacement and measured pixel shift into a closed-loop swipe correction.
pub fn reverse_scroll_feedback(
    target_dy_px: i32,
    measured: Option<PixelScrollDelta>,
    tolerance_px: u32,
    max_step_px: u32,
) -> Option<ScrollFeedback> {
    let m = measured?;
    if max_step_px == 0 {
        return None;
    }
    let residual_px = target_dy_px.saturating_sub(m.dy_px);
    if residual_px.unsigned_abs() <= tolerance_px {
        return Some(ScrollFeedback {
            actual_dy_px: m.dy_px,
            residual_px,
            correction_swipe_dy_px: 0,
            reached: true,
            blocked_at_boundary: false,
        });
    }
    if m.at_boundary {
        return Some(ScrollFeedback {
            actual_dy_px: m.dy_px,
            residual_px,
            correction_swipe_dy_px: 0,
            reached: false,
            blocked_at_boundary: true,
        });
    }
    let limit = i32::try_from(max_step_px).unwrap_or(i32::MAX);
    Some(ScrollFeedback {
        actual_dy_px: m.dy_px,
        residual_px,
        correction_swipe_dy_px: residual_px.clamp(-limit, limit),
        reached: false,
        blocked_at_boundary: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use uma_core::{AnchorZone, PixelFormat};

    fn make_list_frame(w: u32, h: u32, scroll_y: i32, periodic: bool) -> Frame {
        let mut bytes = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            let vy = y as f64 + f64::from(scroll_y);
            let scale = h as f64 / 1280.0;
            let row_u = vy / scale;
            let val = if periodic {
                128.0 + 90.0 * (row_u * std::f64::consts::TAU / 36.0).sin()
            } else {
                // Non-periodic multi-harmonic chirp simulating heterogeneous skill rows.
                120.0
                    + 55.0 * (row_u * 0.041).sin()
                    + 40.0 * (row_u * 0.0173 + 0.7).cos()
                    + 25.0 * ((row_u * 0.0063).sin() * (row_u * 0.11).cos())
            };
            let px = val.round().clamp(0.0, 255.0) as u8;
            for x in 0..w {
                let off = ((y * w + x) * 4) as usize;
                bytes[off] = px;
                bytes[off + 1] = px.saturating_sub(10);
                bytes[off + 2] = px.saturating_add(8);
                bytes[off + 3] = 255;
            }
        }
        Frame {
            frame_id: 1,
            width: w,
            height: h,
            format: PixelFormat::Rgba8,
            captured_at_ms: 0,
            bytes: Arc::from(bytes),
        }
    }

    fn strip_cfg() -> ScrollTrackConfig {
        ScrollTrackConfig::new(AnchoredRegion {
            corners: [0.1, 0.25, 0.9, 0.80],
            zone: AnchorZone::Scale,
        })
    }

    #[test]
    fn measures_forward_and_reverse_scroll_across_resolutions() {
        let cfg = strip_cfg();
        for (w, h, dy) in [(720, 1280, 96), (2160, 3840, 288)] {
            let mapper = ViewportMapper::from_size(w, h).unwrap();
            let prev = make_list_frame(w, h, 0, false);
            let next = make_list_frame(w, h, dy, false);
            let fwd = measure_strip_scroll(&prev, &next, &mapper, &cfg).unwrap();
            assert!((fwd.dy_px - dy).abs() <= 1, "{w}x{h} fwd={fwd:?}");
            assert!((fwd.dy_norm - 0.075).abs() <= 0.002, "{w}x{h} norm={}", fwd.dy_norm);
            assert!(!fwd.at_boundary);

            let rev = measure_strip_scroll(&next, &prev, &mapper, &cfg).unwrap();
            assert!((rev.dy_px + dy).abs() <= 1, "{w}x{h} rev={rev:?}");
            assert!(!rev.at_boundary);
        }
    }

    #[test]
    fn detects_boundary_rejects_flat_and_periodic_and_converges_reverse_feedback() {
        let cfg = strip_cfg();
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        let a = make_list_frame(720, 1280, 0, false);
        let boundary = measure_strip_scroll(&a, &a, &mapper, &cfg).unwrap();
        assert_eq!(boundary.dy_px, 0);
        assert!(boundary.at_boundary);

        let blocked = reverse_scroll_feedback(120, Some(boundary), 4, 150).unwrap();
        assert!(blocked.blocked_at_boundary);
        assert_eq!(blocked.correction_swipe_dy_px, 0);

        let flat = Frame {
            frame_id: 2,
            width: 720,
            height: 1280,
            format: PixelFormat::Rgba8,
            captured_at_ms: 0,
            bytes: Arc::from(vec![240u8; 720 * 1280 * 4]),
        };
        assert!(measure_strip_scroll(&a, &flat, &mapper, &cfg).is_none());

        let per_a = make_list_frame(720, 1280, 0, true);
        let per_b = make_list_frame(720, 1280, 18, true);
        assert!(measure_strip_scroll(&per_a, &per_b, &mapper, &cfg).is_none());

        let overshot = make_list_frame(720, 1280, 180, false);
        let meas = measure_strip_scroll(&a, &overshot, &mapper, &cfg).unwrap();
        let fb = reverse_scroll_feedback(120, Some(meas), 4, 80).unwrap();
        assert!(!fb.reached && !fb.blocked_at_boundary);
        assert_eq!(fb.residual_px, -60);
        assert_eq!(fb.correction_swipe_dy_px, -60);
    }
}
