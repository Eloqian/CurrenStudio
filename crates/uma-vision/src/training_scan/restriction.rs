use crate::{
    AnchoredRegion, RowBand,
    color_probe::{hsv, samples},
};
use uma_core::{Frame, ViewportMapper};

/// Enabled ordinary facilities on the Training screen, in stat order.
/// Only all enabled or one enabled plus four grey icons identifies a mode.
/// Incomplete, faded or mixed evidence has no mask. The SS tile is independent.
pub fn goldship_restrict_check(
    frame: &Frame,
    mapper: &ViewportMapper,
    rows: &[RowBand],
) -> Option<[bool; 5]> {
    let mut enabled = [false; 5];
    for (flag, row) in enabled.iter_mut().zip(rows.get(..5)?) {
        let [x0, y0, x1, y1] = row.region.corners;
        let dx = (x1 - x0) * 0.24;
        let dy = (y1 - y0) * 0.20;
        let icon = AnchoredRegion {
            corners: [x0 + dx, y0 + dy, x1 - dx, y1 - dy],
            zone: row.region.zone,
        };
        let (mut vivid, mut grey, mut count) = (0, 0, 0);
        for rgb in samples(&icon.crop(frame, mapper)?) {
            let p = hsv(rgb);
            vivid += i32::from(p.s >= 0.35 && p.v >= 0.60);
            grey += i32::from(p.s <= 0.13 && (0.20..=0.80).contains(&p.v));
            count += 1;
        }
        *flag = if vivid * 5 >= count {
            true
        } else if grey * 2 >= count && vivid * 20 <= count {
            false
        } else {
            return None;
        };
    }
    matches!(enabled.iter().filter(|&&on| on).count(), 1 | 5).then_some(enabled)
}
