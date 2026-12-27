//! Shared, stage-anchored artwork matching for preparation pickers.
use super::{CARD_SIG_LEN, CARD_SIG_SIDE, CardSignature, CardSignatureIndex, MIN_SIG_NORM};
use crate::AnchoredRegion;
use uma_core::{AnchorZone, Frame, ViewportMapper};

impl CardSignature {
    /// Extract a channel-centered, L2-normalized 16x16 RGB descriptor for `region`.
    /// Returns `None` on flat patches or invalid/out-of-bounds crops.
    pub fn from_region(
        frame: &Frame,
        mapper: &ViewportMapper,
        region: AnchoredRegion,
    ) -> Option<Vec<f32>> {
        rgb_descriptor(frame, mapper, region, MIN_SIG_NORM)
    }
}

fn rgb_descriptor(
    frame: &Frame,
    mapper: &ViewportMapper,
    region: AnchoredRegion,
    min_norm: f32,
) -> Option<Vec<f32>> {
    let crop = region.crop(frame, mapper)?;
    let side = CARD_SIG_SIDE;
    let pixels = side * side;
    let mut channels = [
        Vec::with_capacity(pixels),
        Vec::with_capacity(pixels),
        Vec::with_capacity(pixels),
    ];
    for y in 0..side {
        for x in 0..side {
            let rgb = crop.sample(x, y, side, side);
            for c in 0..3 {
                channels[c].push(rgb[c]);
            }
        }
    }
    let mut vec = Vec::with_capacity(CARD_SIG_LEN);
    for ch in &channels {
        let mean = ch.iter().sum::<f32>() / pixels as f32;
        vec.extend(ch.iter().map(|v| v - mean));
    }
    let norm = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
    if !norm.is_finite() || norm < min_norm {
        return None;
    }
    for v in &mut vec {
        *v /= norm;
    }
    Some(vec)
}

/// Check RMS contrast *before* normalization. A flat background with tiny
/// compression errors otherwise has the same unit norm as real artwork.
pub fn portrait_signature(
    frame: &Frame,
    mapper: &ViewportMapper,
    region: AnchoredRegion,
) -> Option<Vec<f32>> {
    rgb_descriptor(frame, mapper, region, 12.0 * (CARD_SIG_LEN as f32).sqrt())
}

/// A compact row-mean fingerprint for unindexed portraits.
pub fn portrait_key(vector: &[f32]) -> String {
    let bits = vector
        .as_chunks::<CARD_SIG_SIDE>()
        .0
        .iter()
        .fold(0u64, |bits, line| {
            (bits << 1) | u64::from(line.iter().sum::<f32>() > 0.0)
        });
    format!("{bits:x}")
}

pub fn identify_portrait(index: &CardSignatureIndex, vector: &[f32]) -> Option<(u32, f32)> {
    index
        .match_vector(vector, 0.86, 0.03)
        .filter(|(id, _)| *id > 0)
}

pub fn match_portrait(
    frame: &Frame,
    mapper: &ViewportMapper,
    region: AnchoredRegion,
    index: &CardSignatureIndex,
) -> Option<(u32, f32)> {
    identify_portrait(index, &portrait_signature(frame, mapper, region)?)
}

#[derive(Debug, Clone, Copy)]
pub struct PortraitGrid {
    pub bounds: AnchoredRegion,
    pub columns: u8,
    pub rows: u8,
    /// Horizontal and vertical padding per edge, in fractions of the cell pitch.
    pub inset: [f64; 2],
}

pub const SELECTED_TRAINEE: AnchoredRegion = AnchoredRegion {
    corners: [0.055, 0.115, 0.345, 0.278],
    zone: AnchorZone::Scale,
};

pub fn match_selected_trainee_portrait(
    frame: &Frame,
    mapper: &ViewportMapper,
    trainee_index: &CardSignatureIndex,
) -> Option<u32> {
    match_portrait(frame, mapper, SELECTED_TRAINEE, trainee_index).map(|(id, _)| id)
}

impl PortraitGrid {
    pub fn cell(self, row: u8, col: u8) -> AnchoredRegion {
        let [x, y, right, bottom] = self.bounds.corners;
        let dx = (right - x) / f64::from(self.columns);
        let dy = (bottom - y) / f64::from(self.rows);
        let [px, py] = self.inset;
        let x = x + dx * f64::from(col);
        let y = y + dy * f64::from(row);
        AnchoredRegion {
            corners: [
                x + px * dx,
                y + py * dy,
                x + (1.0 - px) * dx,
                y + (1.0 - py) * dy,
            ],
            zone: self.bounds.zone,
        }
    }
}

/// Measure two independent marker colors over a mapped crop. The fixed sample
/// lattice is shared with the other HSV observations.
pub fn marker_ratios(
    frame: &Frame,
    rect: uma_core::StageRect,
    classify: impl Fn(crate::HsvColor) -> (bool, bool),
) -> (f32, f32) {
    let Some(crop) = crate::region::Crop::new(frame, rect) else {
        return (0.0, 0.0);
    };
    let mut counts = [0_u32; 2];
    let mut total = 0;
    for rgb in crate::color_probe::samples(&crop) {
        let (first, second) = classify(crate::color_probe::hsv(rgb));
        counts[0] += u32::from(first);
        counts[1] += u32::from(second);
        total += 1;
    }
    (
        counts[0] as f32 / total as f32,
        counts[1] as f32 / total as f32,
    )
}
