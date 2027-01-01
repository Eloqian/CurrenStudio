use super::EnergyBar;
use crate::{AnchoredRegion, HsvColor, color_probe::hsv, region::Crop};
use uma_core::{AnchorZone, Frame, ViewportMapper};

/// Top HUD regions specify the 100-point interior. Follow the continuous strip
/// through a thin divider, stopping at a sustained edge before the mood badge.
/// Custom, fixed-width crops can report a percentage without a capacity.
pub(crate) fn energy_strip<'a>(
    frame: &'a Frame,
    mapper: &ViewportMapper,
    mut region: AnchoredRegion,
    is_bar: impl Fn(HsvColor) -> bool,
) -> Option<(Crop<'a>, Option<u16>)> {
    let base = region.crop(frame, mapper)?;
    let rect = base.rect();
    // A 100-point calibration must leave room for the 120-point bar.
    let [left, _, right, _] = region.corners;
    if region.zone != AnchorZone::Top || right + 0.20 * (right - left) > 0.84 {
        return Some((base, None));
    }
    region.corners[2] = 0.84;
    let scan = region.crop(frame, mapper)?;
    let seam = (rect.width / 100).clamp(2, 4);
    let mut end = rect.width;
    for x in rect.width..scan.rect().width {
        if is_bar(hsv(scan.rgb(x, rect.height / 2))) {
            end = x + 1;
        } else if x - end >= seam {
            // A 100-point bar's rounded right cap protrudes ~1.2% with anti-aliased edge pixels.
            // Keep the calibrated 100-point interior unless a real extension (>=3%) is present.
            if end - rect.width < rect.width * 3 / 100 {
                return Some((base, Some(100)));
            }
            // Fitted to 27 recorded raises, up to 116: above 100 a point is drawn wider than below.
            let capacity = 100 + ((end as f32 / rect.width as f32 - 1.0048) / 0.01145).round() as u16;
            let strip = Crop::new(frame, uma_core::StageRect { width: end, ..rect })?;
            return Some((strip, Some(capacity)));
        }
    }
    // A continuous patch reaching the search boundary has no visible end cap.
    None
}

impl EnergyBar {
    #[cfg(test)]
    pub(super) fn percent(&self, frame: &Frame, mapper: &ViewportMapper) -> Option<f32> {
        self.read(frame, mapper)?.0
    }

    /// The right edge also locates the mood badge, even if the fill is obscured.
    pub(super) fn read(
        &self,
        frame: &Frame,
        mapper: &ViewportMapper,
    ) -> Option<(Option<f32>, Option<u16>, u32)> {
        let (crop, capacity) = energy_strip(frame, mapper, self.region, |p| {
            self.filled.contains(p) || self.track.contains(p)
        })?;
        Some((self.fill(&crop, capacity), capacity, crop.rect().width))
    }

    fn fill(&self, crop: &Crop<'_>, capacity: Option<u16>) -> Option<f32> {
        let rect = crop.rect();
        let max_seam_run = (rect.width / 100).clamp(2, 4);
        let max_total_seam = max_seam_run * 2;
        let (mut in_track, mut filled, mut seam_run, mut total_seam) = (false, 0u32, 0u32, 0u32);
        for x in 0..rect.width {
            let pixel = hsv(crop.rgb(x, rect.height / 2));
            match (self.filled.contains(pixel), self.track.contains(pixel)) {
                (true, false) if !in_track => {
                    filled = x + 1;
                    seam_run = 0;
                }
                (false, true) => {
                    in_track = true;
                    seam_run = 0;
                }
                (false, false) => {
                    seam_run += 1;
                    total_seam += 1;
                    if seam_run > max_seam_run || total_seam > max_total_seam {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        // The HUD calibration gives the distance between the two endpoints.
        // Its inclusive crop also samples the cap at the right endpoint.
        let span = if capacity == Some(100) {
            rect.width.checked_sub(1)?.max(1)
        } else {
            rect.width
        };
        (total_seam < rect.width).then_some(filled.min(span) as f32 * 100.0 / span as f32)
    }
}
