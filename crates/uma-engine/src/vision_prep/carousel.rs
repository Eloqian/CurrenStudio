use super::{
    Frame, ObservedControls, OcrTextBox, ScenarioContext, ViewportMapper,
};
use uma_core::AnchorZone;
use uma_vision::{AnchoredRegion, ButtonSpec, ColorMarker, HsvRange, probe_button};

/// Physical CN carousel order. The client shows panels even for scenarios
/// this application does not run. The game IDs are independent of position.
const GAME_PANELS: &[(u8, &[&str])] = &[
    (1, &["URA", "U.R.A"]),
    (2, &["青春杯"]),
    (4, &["巅峰杯", "高峰杯", "轨道"]),
    (3, &["巅峰现场", "偶像", "Live"]),
    (5, &["荣耀女神杯", "三女神"]),
    (6, &["凯旋门", "L'Arc", "逐星之旅"]),
    (7, &["U.A.F", "UAF"]),
];

// Probe the side controls in stage space. A flat background
// (even a green one) and a greyed-out arrow both lack enabled-button evidence.
const NEXT: ButtonSpec = ButtonSpec {
    region: AnchoredRegion {
        corners: [0.88, 0.325, 0.96, 0.375],
        zone: AnchorZone::Scale,
    },
    background: HsvRange {
        hue_deg: [65.0, 125.0],
        saturation: [0.35, 1.0],
        value: [0.50, 1.0],
    },
    min_coverage: 0.05,
    min_contrast: 0.15,
    expected_label: None,
};

const PREVIOUS: ButtonSpec = ButtonSpec {
    region: AnchoredRegion {
        corners: [0.04, 0.325, 0.12, 0.375],
        zone: AnchorZone::Scale,
    },
    ..NEXT
};

/// Fallback when OCR misses the banner. Require the whole icon strip:
/// one green active marker, every other marker grey, in carousel order.
/// CN clients before UAF show six centred markers instead of seven.
fn focused_icon(frame: &Frame, mapper: &ViewportMapper) -> Option<usize> {
    let strip = |count: usize| {
        let mut focused = None;
        for i in 0..count {
            let x = 0.50 + (i as f64 - (count - 1) as f64 * 0.5) * 0.11;
            let marker = ColorMarker {
                region: AnchoredRegion {
                    corners: [x - 0.012, 0.64, x + 0.012, 0.649],
                    zone: AnchorZone::Center,
                },
                present: NEXT.background,
                absent: HsvRange {
                    hue_deg: [0.0, 360.0],
                    saturation: [0.0, 0.15],
                    value: [0.45, 0.84],
                },
            };
            if marker.observe(frame, mapper)? && focused.replace(i).is_some() {
                return None;
            }
        }
        focused
    };
    match (strip(6), strip(7)) {
        (Some(kind), None) | (None, Some(kind)) => Some(kind),
        _ => None,
    }
}

fn focused_in(
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    corners: [f64; 4],
) -> Option<usize> {
    let panel = AnchoredRegion {
        corners,
        zone: AnchorZone::Scale,
    }
    .pixels(mapper)?;
    let center = mapper.stage.x + mapper.stage.width / 2;
    let mut nearest = None;
    let mut distance = u32::MAX;
    for b in boxes.iter().filter(|b| b.centered_in(panel)) {
        let Some(text) = b.confident_text(0.85) else {
            continue;
        };
        let offset = (b.rect_px.x + b.rect_px.width / 2).abs_diff(center);
        for (index, (_, markers)) in GAME_PANELS.iter().enumerate() {
            if !markers.iter().any(|m| text.contains(m)) {
                continue;
            }
            if offset < distance {
                nearest = Some(index);
                distance = offset;
            } else if offset == distance && nearest != Some(index) {
                nearest = None;
            }
        }
    }
    nearest
}

pub(super) fn focused(mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<usize> {
    // Adjacent panels can be legible. Rank title matches by horizontal distance
    // to the stage centre first, then fall back to the single focused synopsis box.
    focused_in(mapper, boxes, [0.20, 0.10, 0.80, 0.60])
        .or_else(|| focused_in(mapper, boxes, [0.12, 0.68, 0.88, 0.78]))
}

pub(super) fn bind(
    ctx: &mut ScenarioContext<'_>,
    frame: &Frame,
    mapper: &ViewportMapper,
    controls: &ObservedControls,
) {
    if !mapper.pillarbox_verified
        || (mapper.raw_width, mapper.raw_height) != (frame.width, frame.height)
    {
        return;
    }
    let Some(current) =
        focused(mapper, &controls.prep_ocr_boxes).or_else(|| focused_icon(frame, mapper))
    else {
        return;
    };
    let target = GAME_PANELS.len() - 1; // UAF is the last panel on the CN client.
    if current == target {
        ctx.prep.scenario_button = controls.continue_button;
    } else {
        let directions = if target < current {
            [&PREVIOUS, &NEXT]
        } else {
            [&NEXT, &PREVIOUS]
        };
        ctx.prep.scenario_arrow = directions
            .into_iter()
            .find_map(|arrow| probe_button(frame, mapper, arrow, &[], 0.85))
            .map(|hit| (hit.tap_center.0 as i32, hit.tap_center.1 as i32));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StateCommitter;
    use crate::runtime_tests::{proposal, screen};
    use crate::vision_prep::tests::mk;
    use uma_core::{AppConfig, SceneId, StateSource};

    #[test]
    fn only_one_focused_icon_can_choose_a_direction_without_text() {
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        let game = StateCommitter::new("t", StateSource::Vision)
            .commit(proposal("icons"))
            .unwrap();
        let scr = screen(SceneId::PrepScenario);
        let green = [100, 220, 30, 255];
        let mut rects = vec![
            ([0.065, 0.34, 0.096, 0.36], green),
            ([0.905, 0.34, 0.936, 0.36], green),
        ];
        for i in 0..7 {
            let x = 0.17 + i as f64 * 0.11;
            rects.push((
                [x - 0.015, 0.637, x + 0.015, 0.652],
                if i == 4 { green } else { [170; 4] },
            ));
        }
        let cfg = AppConfig {
            ..Default::default()
        };
        for right_arrow in [true, false] {
            if !right_arrow {
                rects[1].1 = [170; 4];
            }
            let frame = mk(720, 1280, &rects);
            let mut ctx = ScenarioContext::new(&game, &scr, &cfg, 0);
            bind(&mut ctx, &frame, &mapper, &ObservedControls::default());
            assert_eq!(focused_icon(&frame, &mapper), Some(4));
            assert_eq!(ctx.prep.scenario_arrow.unwrap().0 > 360, right_arrow);
        }
        rects[3].1 = green;
        assert_eq!(focused_icon(&mk(720, 1280, &rects), &mapper), None);
    }
}
