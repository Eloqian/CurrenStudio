//! Four-zone normalized coordinate mapper anchored on canonical 720x1280 space.

use serde::{Deserialize, Serialize};

pub const CANONICAL_WIDTH: u32 = 720;
pub const CANONICAL_HEIGHT: u32 = 1280;
pub const CANONICAL_ASPECT: f64 = CANONICAL_WIDTH as f64 / CANONICAL_HEIGHT as f64;
pub const TALL_TOP_BAND: f64 = 210.0;
pub const TALL_BOTTOM_BAND: f64 = 210.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnchorZone {
    Scale,
    Top,
    Bottom,
    Center,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AspectMode {
    Exact9x16,
    Pillarbox,
    TallPhone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewportMapper {
    pub raw_width: u32,
    pub raw_height: u32,
    pub stage: StageRect,
    pub aspect_mode: AspectMode,
    pub pillarbox_verified: bool,
}

impl ViewportMapper {
    pub fn from_size(raw_width: u32, raw_height: u32) -> Result<Self, String> {
        if raw_width == 0 || raw_height == 0 {
            return Err(format!("invalid frame dimensions: {raw_width}x{raw_height}"));
        }
        let ratio = raw_width as f64 / raw_height as f64;
        if (ratio - CANONICAL_ASPECT).abs() <= 0.015 {
            return Ok(Self {
                raw_width,
                raw_height,
                stage: StageRect {
                    x: 0,
                    y: 0,
                    width: raw_width,
                    height: raw_height,
                },
                aspect_mode: AspectMode::Exact9x16,
                pillarbox_verified: true,
            });
        }
        if ratio > CANONICAL_ASPECT {
            let cw = ((raw_height as f64 * CANONICAL_ASPECT).round() as u32).max(1);
            let cx = raw_width.saturating_sub(cw) / 2;
            return Ok(Self {
                raw_width,
                raw_height,
                stage: StageRect {
                    x: cx,
                    y: 0,
                    width: cw,
                    height: raw_height,
                },
                aspect_mode: AspectMode::Pillarbox,
                pillarbox_verified: false,
            });
        }
        Ok(Self {
            raw_width,
            raw_height,
            stage: StageRect {
                x: 0,
                y: 0,
                width: raw_width,
                height: raw_height,
            },
            aspect_mode: AspectMode::TallPhone,
            pillarbox_verified: true,
        })
    }

    /// Detect horizontal non-black playfield margins from a top-down RGBA8 frame.
    /// Defers locking pillarbox bounds if the frame is an all-black transition.
    pub fn detect_from_rgba(
        raw_width: u32,
        raw_height: u32,
        rgba: &[u8],
    ) -> Result<Self, String> {
        let expected = (raw_width as usize)
            .checked_mul(raw_height as usize)
            .and_then(|px| px.checked_mul(4))
            .ok_or_else(|| "frame dimensions overflow".to_string())?;
        if rgba.len() < expected {
            return Err(format!(
                "rgba buffer too short: got {}, need {expected}",
                rgba.len()
            ));
        }
        let mut mapper = Self::from_size(raw_width, raw_height)?;
        if mapper.aspect_mode != AspectMode::Pillarbox {
            return Ok(mapper);
        }

        // Re-evaluate both margins even when the surface dimensions are unchanged.
        // Walk contiguous rows and only search outside the extent already observed.
        let width = raw_width as usize;
        let (mut left, mut right) = (width, 0);
        let lit = |p: &[u8; 4]| p[0] > 12 || p[1] > 12 || p[2] > 12;
        for row in rgba[..expected].as_chunks::<4>().0.chunks_exact(width).step_by(4) {
            if let Some(x) = row[..left].iter().position(lit) {
                left = x;
            }
            if let Some(x) = row[right..].iter().rposition(lit) {
                right += x + 1;
            }
        }
        let detected_w = right.saturating_sub(left) as u32;
        let detected_aspect = detected_w as f64 / raw_height as f64;
        if (detected_aspect - CANONICAL_ASPECT).abs() <= 0.03 {
            mapper.stage.x = left as u32;
            mapper.stage.width = detected_w;
            mapper.pillarbox_verified = true;
        } else if raw_width > raw_height && detected_w == raw_width {
            // Both edges are lit. This is a full-width surface, never a verified portrait.
            mapper.stage.x = 0;
            mapper.stage.width = raw_width;
        }
        Ok(mapper)
    }

    pub fn is_full_width_landscape(&self) -> bool {
        self.raw_width > self.raw_height && !self.pillarbox_verified && self.stage.width == self.raw_width
    }

    pub fn is_integer_scale(&self) -> bool {
        matches!(
            self.aspect_mode,
            AspectMode::Exact9x16 | AspectMode::Pillarbox
        ) && self.stage.width.is_multiple_of(CANONICAL_WIDTH)
            && self.stage.height.is_multiple_of(CANONICAL_HEIGHT)
    }

    pub fn to_device(&self, x: f64, y: f64, zone: AnchorZone) -> (i32, i32) {
        if self.aspect_mode != AspectMode::TallPhone {
            let dx = self.stage.x as f64 + (x / CANONICAL_WIDTH as f64) * self.stage.width as f64;
            let dy = self.stage.y as f64 + (y / CANONICAL_HEIGHT as f64) * self.stage.height as f64;
            return self.clamp(dx, dy);
        }

        let scale = self.raw_width as f64 / CANONICAL_WIDTH as f64;
        let dx = x * scale;
        let resolved = match zone {
            AnchorZone::Scale => infer_zone(y),
            other => other,
        };
        let dy = match resolved {
            AnchorZone::Top => y * scale,
            AnchorZone::Bottom => self.raw_height as f64 - (CANONICAL_HEIGHT as f64 - y) * scale,
            AnchorZone::Center | AnchorZone::Scale => {
                let extra_y = self.raw_height as f64 - CANONICAL_HEIGHT as f64 * scale;
                y * scale + extra_y * 0.5
            }
        };
        self.clamp(dx, dy)
    }

    pub fn to_canonical(&self, dx: f64, dy: f64, zone: AnchorZone) -> (f64, f64) {
        if self.aspect_mode != AspectMode::TallPhone {
            let cx = ((dx - self.stage.x as f64) / self.stage.width as f64) * CANONICAL_WIDTH as f64;
            let cy =
                ((dy - self.stage.y as f64) / self.stage.height as f64) * CANONICAL_HEIGHT as f64;
            return (cx, cy);
        }
        let scale = self.raw_width as f64 / CANONICAL_WIDTH as f64;
        let cx = dx / scale;
        let resolved = match zone {
            AnchorZone::Scale => {
                if dy < TALL_TOP_BAND * scale {
                    AnchorZone::Top
                } else if dy >= self.raw_height as f64 - TALL_BOTTOM_BAND * scale {
                    AnchorZone::Bottom
                } else {
                    AnchorZone::Center
                }
            }
            other => other,
        };
        let cy = match resolved {
            AnchorZone::Top => dy / scale,
            AnchorZone::Bottom => CANONICAL_HEIGHT as f64 - (self.raw_height as f64 - dy) / scale,
            AnchorZone::Center | AnchorZone::Scale => {
                let extra_y = self.raw_height as f64 - CANONICAL_HEIGHT as f64 * scale;
                (dy - extra_y * 0.5) / scale
            }
        };
        (cx, cy)
    }

    fn clamp(&self, x: f64, y: f64) -> (i32, i32) {
        let max_x = self.raw_width.saturating_sub(1) as i32;
        let max_y = self.raw_height.saturating_sub(1) as i32;
        let ix = (x.round() as i32).clamp(0, max_x);
        let iy = (y.round() as i32).clamp(0, max_y);
        (ix, iy)
    }
}

fn infer_zone(y: f64) -> AnchorZone {
    if y < TALL_TOP_BAND {
        AnchorZone::Top
    } else if y >= CANONICAL_HEIGHT as f64 - TALL_BOTTOM_BAND {
        AnchorZone::Bottom
    } else {
        AnchorZone::Center
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_resolutions_map_accurately() {
        let m720 = ViewportMapper::from_size(720, 1280).unwrap();
        assert_eq!(m720.aspect_mode, AspectMode::Exact9x16);
        assert!(m720.is_integer_scale());
        assert_eq!(m720.to_device(360.0, 640.0, AnchorZone::Scale), (360, 640));

        let m1080 = ViewportMapper::from_size(1080, 1920).unwrap();
        assert_eq!(m1080.aspect_mode, AspectMode::Exact9x16);
        assert!(!m1080.is_integer_scale());
        assert_eq!(m1080.to_device(360.0, 640.0, AnchorZone::Scale), (540, 960));

        let m1440 = ViewportMapper::from_size(1440, 2560).unwrap();
        assert_eq!(m1440.aspect_mode, AspectMode::Exact9x16);
        assert!(m1440.is_integer_scale());
        assert_eq!(m1440.to_device(360.0, 640.0, AnchorZone::Scale), (720, 1280));
    }

    #[test]
    fn pillarbox_defers_lock_on_black_frame_then_calibrates() {
        let black = vec![0u8; 1920 * 1080 * 4];
        let deferred = ViewportMapper::detect_from_rgba(1920, 1080, &black).unwrap();
        assert_eq!(deferred.aspect_mode, AspectMode::Pillarbox);
        assert!(!deferred.pillarbox_verified);
        assert!(!deferred.is_full_width_landscape());
        let full = ViewportMapper::detect_from_rgba(320, 180, &[96; 320 * 180 * 4]).unwrap();
        assert!(full.is_full_width_landscape());
        assert!(!full.pillarbox_verified);
        assert_eq!(full.to_device(360., 640., AnchorZone::Center), (160, 90));

        let mut lit = black;
        let x_start = 660u32;
        let x_end = 1268u32;
        for y in 0..1080u32 {
            for x in x_start..x_end {
                let idx = (y as usize * 1920 + x as usize) * 4;
                lit[idx] = 200;
                lit[idx + 1] = 200;
                lit[idx + 2] = 200;
                lit[idx + 3] = 255;
            }
        }
        let locked = ViewportMapper::detect_from_rgba(1920, 1080, &lit).unwrap();
        assert!(locked.pillarbox_verified);
        assert_eq!(locked.stage.x, x_start);
        assert_eq!(locked.stage.width, x_end - x_start);

        let mut wide_lit = vec![0u8; 1920 * 1080 * 4];
        for y in 0..1080u32 {
            for x in 100..1800u32 {
                let idx = (y as usize * 1920 + x as usize) * 4;
                wide_lit[idx] = 200;
                wide_lit[idx + 3] = 255;
            }
        }
        let mismatched = ViewportMapper::detect_from_rgba(1920, 1080, &wide_lit).unwrap();
        assert!(!mismatched.pillarbox_verified);
        assert!(!mismatched.is_full_width_landscape());
    }

    #[test]
    fn offset_landscape_roundtrips_and_decorated_margins_stay_unverified() {
        for (w, h, width) in [(1280, 720, 405), (3840, 2160, 1215)] {
            let mut pixels = vec![0; (w * h * 4) as usize];
            for x in [w / 4, w / 4 + 1] {
                for row in pixels.chunks_exact_mut(w as usize * 4) {
                    row.fill(0);
                    row[(x * 4) as usize..((x + width) * 4) as usize].fill(200);
                }
                let m = ViewportMapper::detect_from_rgba(w, h, &pixels).unwrap();
                assert!(m.pillarbox_verified);
                assert_eq!((m.stage.x, m.stage.width), (x, width));
                let (dx, dy) = m.to_device(360.0, 640.0, AnchorZone::Scale);
                let (cx, cy) = m.to_canonical(dx as f64, dy as f64, AnchorZone::Scale);
                assert!((cx - 360.0).abs() < 1.0 && (cy - 640.0).abs() < 1.0);
            }
            pixels[0] = 255;
            let decorated = ViewportMapper::detect_from_rgba(w, h, &pixels).unwrap();
            assert!(!decorated.pillarbox_verified);
        }
    }

    #[test]
    fn tall_phone_three_band_roundtrip_is_consistent() {
        let m = ViewportMapper::from_size(1080, 2400).unwrap();
        assert_eq!(m.aspect_mode, AspectMode::TallPhone);

        for (cx, cy, zone) in [
            (360.0, 120.0, AnchorZone::Top),
            (360.0, 640.0, AnchorZone::Center),
            (360.0, 1180.0, AnchorZone::Bottom),
        ] {
            let (dx, dy) = m.to_device(cx, cy, zone);
            let (rx, ry) = m.to_canonical(dx as f64, dy as f64, zone);
            assert!((rx - cx).abs() < 1.0, "x mismatch: {rx} vs {cx}");
            assert!((ry - cy).abs() < 1.0, "y mismatch: {ry} vs {cy}");
        }
    }

    #[test]
    fn zero_dimensions_return_error() {
        assert!(ViewportMapper::from_size(0, 1280).is_err());
        assert!(ViewportMapper::from_size(720, 0).is_err());
    }
}
