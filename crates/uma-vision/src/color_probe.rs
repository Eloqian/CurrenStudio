//! Color signatures are supplied by the screen layout. Hue intervals may cross red (360°).
use crate::{AnchoredRegion, HsvColor, RgbMean, region::Crop};
use serde::{Deserialize, Serialize};
use uma_core::{Frame, ViewportMapper};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct HsvRange {
    pub hue_deg: [f32; 2],
    pub saturation: [f32; 2],
    pub value: [f32; 2],
}

impl HsvRange {
    pub(crate) fn contains(self, c: HsvColor) -> bool {
        let [start, end] = self.hue_deg;
        let hue = if start <= end {
            (start..=end).contains(&c.h_deg)
        } else {
            c.h_deg >= start || c.h_deg <= end
        };
        hue && (0.0..=360.0).contains(&start)
            && (0.0..=360.0).contains(&end)
            && (self.saturation[0]..=self.saturation[1]).contains(&c.s)
            && (self.value[0]..=self.value[1]).contains(&c.v)
    }
}

pub(crate) fn hsv([r, g, b]: [f32; 3]) -> HsvColor {
    RgbMean { r, g, b }.to_hsv()
}

// Sample native pixels on a fixed normalized lattice. A small marker can be cropped tightly.
pub(crate) fn samples(crop: &Crop<'_>) -> impl Iterator<Item = [f32; 3]> {
    let rect = crop.rect();
    (0..16).flat_map(move |y| {
        (0..32).map(move |x| {
            let center = |i: u32, n: u32, size: u32| {
                ((u64::from(2 * i + 1) * u64::from(size)) / u64::from(2 * n)) as u32
            };
            crop.rgb(center(x, 32, rect.width), center(y, 16, rect.height))
        })
    })
}

/// Find the unique signature with an absolute majority. Mixed or unrecognized colors are unknown.
pub(crate) fn dominant(crop: &Crop<'_>, colors: &[HsvRange]) -> Option<usize> {
    unique_color(crop, colors, |hits, total| hits > total / 2)
}

fn unique_color(
    crop: &Crop<'_>,
    colors: &[HsvRange],
    qualifies: impl Fn(usize, usize) -> bool,
) -> Option<usize> {
    let mut counts = vec![0; colors.len()];
    let mut total = 0;
    for rgb in samples(crop) {
        let pixel = hsv(rgb);
        for (count, color) in counts.iter_mut().zip(colors) {
            *count += usize::from(color.contains(pixel));
        }
        total += 1;
    }
    let mut winners = counts.iter().enumerate().filter(|(_, n)| qualifies(**n, total));
    let (idx, _) = winners.next()?;
    winners.next().is_none().then_some(idx)
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ColorMarker {
    pub region: AnchoredRegion,
    pub present: HsvRange,
    pub absent: HsvRange,
}

impl ColorMarker {
    pub fn observe(&self, frame: &Frame, mapper: &ViewportMapper) -> Option<bool> {
        dominant(
            &self.region.crop(frame, mapper)?,
            &[self.present, self.absent],
        )
        .map(|index| index == 0)
    }


    /// Observe a badge that floats over an arbitrary 3D scene background (sky,
    /// clouds, grass, indoor walls) where absent pixels have no fixed UI color.
    /// Keeps an explicit 5%..70% deadband so transitions/fades still fail closed.
    pub fn observe_open_background(&self, frame: &Frame, mapper: &ViewportMapper) -> Option<bool> {
        let crop = self.region.crop(frame, mapper)?;
        let (mut hits, mut total) = (0usize, 0usize);
        for rgb in samples(&crop) {
            hits += usize::from(self.present.contains(hsv(rgb)));
            total += 1;
        }
        if total == 0 {
            return None;
        }
        if hits * 100 >= total * 70 {
            Some(true)
        } else if hits * 100 <= total * 5 {
            Some(false)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_core::{AnchorZone, PixelFormat};

    fn solid_frame(rgb: [u8; 3]) -> Frame {
        let mut bytes = Vec::with_capacity(64 * 64 * 4);
        for _ in 0..64 * 64 {
            bytes.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
        Frame {
            frame_id: 1, width: 64, height: 64, captured_at_ms: 0,
            format: PixelFormat::Rgba8, bytes: bytes.into(),
        }
    }

    #[test]
    fn open_background_badge_distinguishes_hint_sky_clouds_and_mixed_transition() {
        let mapper = ViewportMapper::from_size(64, 64).unwrap();
        let marker = ColorMarker {
            region: AnchoredRegion { corners: [0.0, 0.0, 1.0, 1.0], zone: AnchorZone::Scale },
            present: HsvRange { hue_deg: [330.0, 345.0], saturation: [0.60, 1.0], value: [0.90, 1.0] },
            absent: HsvRange { hue_deg: [15.0, 145.0], saturation: [0.40, 1.0], value: [0.50, 1.0] },
        };
        // Vivid rose-pink `!` badge HSV(337, 0.67, 1.0) -> RGB(255, 84, 149)
        assert_eq!(marker.observe_open_background(&solid_frame([255, 84, 149]), &mapper), Some(true));
        // Blue sky HSV(205, 0.59, 0.99) -> RGB(104, 192, 252), white cloud HSV(326, 0.03, 1.0) -> RGB(255, 247, 252)
        assert_eq!(marker.observe_open_background(&solid_frame([104, 192, 252]), &mapper), Some(false));
        assert_eq!(marker.observe_open_background(&solid_frame([255, 247, 252]), &mapper), Some(false));
        // Mixed 37.5% pink / 62.5% sky stays ambiguous (None)
        let mut mixed = solid_frame([104, 192, 252]);
        let mut buf = mixed.bytes.to_vec();
        for y in 0..24 {
            for x in 0..64 {
                let i = (y * 64 + x) * 4;
                buf[i..i + 4].copy_from_slice(&[255, 84, 149, 255]);
            }
        }
        mixed.bytes = buf.into();
        assert_eq!(marker.observe_open_background(&mixed, &mapper), None);
    }
}
