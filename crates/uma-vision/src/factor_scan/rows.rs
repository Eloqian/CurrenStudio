use super::*;

/// The list ends just above 因子一览. Its start scrolls with the rows, so the first
/// slot of the plain page can rise by the height of the 因子 heading.
const LIST_BOTTOM: f64 = 0.70;
const HEADING: f64 = 0.0425;
const EDGE: f64 = 0.003;

/// Tops of the rows that are entirely inside the list. A scrolled list rests at any
/// offset, so the printed names decide where its rows are. Without a scroll the
/// calibrated grid is kept as it is.
fn slots(
    mapper: &ViewportMapper, layout: &FactorResultLayout, boxes: &[OcrTextBox],
    start: f64, pitch: f64, carousel: bool,
) -> Vec<f64> {
    let grid = || (0..layout.max_rows).map(|i| start + f64::from(i) * pitch).collect();
    let top = if carousel { start } else { start - HEADING };
    let list = AnchoredRegion {
        corners: [layout.row_x_range[0], top, layout.row_x_range[1], LIST_BOTTOM], zone: AnchorZone::Scale,
    };
    let row = |y: f64| AnchoredRegion { corners: [0.0, y, 1.0, y + pitch], zone: AnchorZone::Scale }.pixels(mapper);
    let (Some(list), Some(first)) = (list.pixels(mapper), row(start)) else { return grid() };
    // Distance of every name from the nearest calibrated row centre, in rows.
    let centre = f64::from(first.y) + f64::from(first.height) * layout.row_height / pitch / 2.0;
    let offsets: Vec<f64> = boxes
        .iter()
        .filter(|b| b.centered_in(list))
        .filter(|b| b.confident_text(ROW_LABEL_MIN_CONFIDENCE).is_some_and(|t| {
            let t = clean_row_label(t);
            !t.is_empty() && t != "因子" && !is_bullet_noise(t)
        }))
        .map(|b| {
            let y = f64::from(b.rect_px.y) + f64::from(b.rect_px.height) / 2.0;
            let rows = (y - centre) / f64::from(first.height);
            rows - rows.round()
        })
        .collect();
    let near = |a: f64, b: f64| {
        let d = a - b;
        d - d.round()
    };
    let votes = |at: f64| offsets.iter().filter(|&&o| near(o, at).abs() < 0.1).count();
    let mut best = (0.0, votes(0.0));
    for &at in &offsets {
        if votes(at) > best.1 {
            best = (at, votes(at));
        }
    }
    if best.0 == 0.0 {
        return grid();
    }
    let agreed: Vec<f64> = offsets.iter().map(|&o| near(o, best.0)).filter(|d| d.abs() < 0.1).collect();
    let shift = (best.0 + agreed.iter().sum::<f64>() / agreed.len() as f64) * pitch;
    (-1..=i32::from(layout.max_rows))
        .map(|i| start + shift + f64::from(i) * pitch)
        .filter(|&y| y >= top - EDGE && y + layout.row_height <= LIST_BOTTOM + EDGE)
        .collect()
}

pub(super) fn observe_rows(
    frame: &Frame,
    mapper: &ViewportMapper,
    layout: &FactorResultLayout,
    boxes: &[OcrTextBox],
    out: &mut ObservedFactorScreen,
) -> u8 {
    let row_y_start = if out.carousel_count.is_some() {
        layout.carousel_row_y_start.unwrap_or(0.160)
    } else {
        layout.row_y_start
    };
    let row_y_pitch = if out.carousel_count.is_some() {
        layout.carousel_row_y_pitch.unwrap_or(0.0628)
    } else {
        layout.row_y_pitch
    };
    let mut occupied = 0;
    for (idx, y0) in (0u8..).zip(slots(mapper, layout, boxes, row_y_start, row_y_pitch, out.carousel_count.is_some())) {
        let row_region = AnchoredRegion {
            corners: [layout.row_x_range[0], y0, layout.row_x_range[1], y0 + layout.row_height],
            zone: AnchorZone::Scale,
        };
        let Some(row_rect) = row_region.pixels(mapper) else {
            out.unreadable_row = true;
            continue;
        };
        let label = boxes
            .iter()
            .filter(|b| b.centered_in(row_rect))
            .filter_map(|b| {
                b.confident_text(ROW_LABEL_MIN_CONFIDENCE)
                    .map(clean_row_label)
                    .filter(|t| !t.is_empty() && !is_bullet_noise(t))
                    .map(|t| (b.rect_px.width, t))
            })
            .max_by_key(|(w, _)| *w)
            .map(|(_, t)| t);
        let stars = count_gold_stars(frame, mapper, layout, y0);
        let Some(name) = label else {
            out.unreadable_row |= stars != Some(0) || boxes.iter().any(|b| b.centered_in(row_rect)
                && !b.text.trim().is_empty() && !is_bullet_noise(b.text.trim()));
            continue;
        };
        out.unreadable_row |= matches!(stars, None | Some(0)) || idx != occupied;
        let stars = stars.unwrap_or(0);
        occupied += 1;
        match classify_row_kind(frame, mapper, layout, y0) {
            FactorRowKind::Blue => {
                let stat = parse_blue_stat(name);
                out.unreadable_row |= out.blue_stat.is_some() || stat.is_none();
                out.blue_stat = stat;
                out.blue_stars = stars;
            }
            FactorRowKind::Red => {
                let tag = parse_red_tag(name);
                out.unreadable_row |= out.red_tag.is_some() || tag.is_none();
                out.red_tag = tag.map(str::to_owned);
                out.red_stars = stars;
            }
            FactorRowKind::Green => {
                out.unreadable_row |= out.green_stars > 0;
                out.green_label = Some(name.to_owned());
                out.green_stars = stars;
            }
            FactorRowKind::White => {
                out.has_ura_factor |= name.contains("URA") || name.contains("ura");
                out.white_factors.push(ObservedFactorRow {
                    name: name.to_owned(),
                    stars,
                });
            }
        }
    }
    occupied
}
