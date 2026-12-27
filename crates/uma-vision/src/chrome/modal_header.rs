use crate::{
    AnchoredRegion,
    color_probe::{HsvRange, hsv},
};
use uma_core::{AnchorZone, Frame, ViewportMapper};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModalHeaderKind {
    UmaGreen,
    PinkMilestone,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModalHeaderHit {
    pub kind: ModalHeaderKind,
    pub top_norm: f64,
    pub bottom_norm: f64,
}

const GREEN: HsvRange = HsvRange { hue_deg: [62.0, 125.0], saturation: [0.42, 1.0], value: [0.50, 1.0] };
const PINK: HsvRange = HsvRange { hue_deg: [315.0, 20.0], saturation: [0.35, 1.0], value: [0.55, 1.0] };

/// Six adjacent 0.005 bands cover 0.030. Return the first complete run,
/// including the exclusive lower edge (titles may interrupt the center).
pub fn detect_modal_header(frame: &Frame, mapper: &ViewportMapper) -> Option<ModalHeaderHit> {
    if mapper.is_full_width_landscape() {
        return None;
    }
    let stage = AnchoredRegion { corners: [0., 0., 1., 1.], zone: AnchorZone::Scale }.crop(frame, mapper)?;
    let x = |u: f64| (u * f64::from(stage.rect().width)).round() as u32;
    let wing: [_; 32] = std::array::from_fn(|i| {
        let u = 0.06 + 0.22 * i as f64 / 31.0;
        [x(u), x(1.0 - u)]
    });
    let mut run = None;
    for row in 2..=110 {
        let (_, dy) = mapper.to_device(
            0.,
            f64::from(row) / 200. * f64::from(uma_core::viewport::CANONICAL_HEIGHT),
            AnchorZone::Scale,
        );
        let y = (dy as u32).saturating_sub(stage.rect().y).min(stage.rect().height.saturating_sub(1));
        let pixel = |col: u32| hsv(stage.rgb(col.min(stage.rect().width - 1), y));
        let inset = |range: HsvRange| {
            // With two edge samples, <25% requires both to be clear.
            !range.contains(pixel(x(0.005)))
                && !range.contains(pixel(x(0.995)))
                && [0, 1]
                    .into_iter()
                    .all(|side| wing.iter().filter(|cols| !range.contains(pixel(cols[side]))).nth(8).is_none())
        };
        let kind = if inset(GREEN) {
            Some(ModalHeaderKind::UmaGreen)
        } else if inset(PINK) {
            Some(ModalHeaderKind::PinkMilestone)
        } else {
            None
        };
        if let Some((prev, start)) = run {
            if kind == Some(prev) {
                continue;
            }
            if row - start >= 6 {
                return Some(hit(prev, start, row));
            }
        }
        run = kind.map(|k| (k, row));
    }
    let (kind, start) = run?;
    (111 - start >= 6).then(|| hit(kind, start, 111))
}

fn hit(kind: ModalHeaderKind, start: u32, end: u32) -> ModalHeaderHit {
    ModalHeaderHit { kind, top_norm: f64::from(start) / 200., bottom_norm: f64::from(end) / 200. }
}
