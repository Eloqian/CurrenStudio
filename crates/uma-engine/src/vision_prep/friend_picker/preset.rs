//! Summary carousel. The row of dots says which preset is shown, whatever its name is.
use super::{
    Frame, OcrTextBox, ScenarioContext, ViewportMapper, labels, rect_center, region, unambiguous,
};
use uma_vision::{ButtonSpec, ColorMarker, HsvRange, probe_button};

const ACTIVE: HsvRange = HsvRange {
    hue_deg: [65.0, 125.0],
    saturation: [0.35, 1.0],
    value: [0.50, 1.0],
};

fn number(text: &str) -> Option<u8> {
    let compact: String = text.split_whitespace().collect();
    let value = ["编组", "卡组", "编成", "预设", "队伍", "协助卡组"]
        .into_iter()
        .find_map(|prefix| compact.strip_prefix(prefix))
        .unwrap_or(&compact)
        .trim_start_matches([':', '：']);
    let current = value.strip_suffix("/10").unwrap_or(value);
    current.parse::<u8>().ok().filter(|n| (1..=10).contains(n))
}

fn active_dot(frame: &Frame, mapper: &ViewportMapper) -> Option<u8> {
    let mut current = None;
    for i in 0..10 {
        let x = 0.4000 + f64::from(i) * 0.02222;
        let marker = ColorMarker {
            region: region([x - 0.0035, 0.765, x + 0.0035, 0.772]),
            present: ACTIVE,
            // Brown on the track behind the page.
            absent: HsvRange {
                hue_deg: [10.0, 35.0],
                saturation: [0.45, 0.90],
                value: [0.40, 0.70],
            },
        };
        if marker.observe(frame, mapper)? && current.replace(i + 1).is_some() {
            return None;
        }
    }
    current
}

fn arrow(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    forward: bool,
) -> Option<(i32, i32)> {
    let (x, names) = if forward {
        (0.958, ["下一组", "▶", "›", ">"])
    } else {
        (0.042, ["上一组", "◀", "‹", "<"])
    };
    if let Some(b) = labels(mapper, boxes, [x - 0.04, 0.16, x + 0.04, 0.72])
        .find(|b| b.confident_text(0.85).is_some_and(|t| names.contains(&t)))
    {
        return Some(rect_center(b.rect_px));
    }
    let control = ButtonSpec {
        region: region([x - 0.025, 0.423, x + 0.025, 0.471]),
        background: ACTIVE,
        min_coverage: 0.05,
        min_contrast: 0.15,
        expected_label: None,
    };
    probe_button(frame, mapper, &control, &[], 0.85).map(|hit| rect_center(hit.bounds_px))
}

pub(super) fn bind(
    ctx: &mut ScenarioContext<'_>,
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) {
    let indicator = labels(mapper, boxes, [0.045, 0.158, 0.84, 0.225])
        .chain(labels(mapper, boxes, [0.16, 0.625, 0.84, 0.790]))
        .filter_map(|b| number(b.confident_text(0.85)?));
    // A player can rename a deck, even to the number of another one.
    let current = active_dot(frame, mapper).or_else(|| unambiguous(indicator));
    ctx.prep.observed_deck_preset = current;
    if let (Some(want @ 1..=10), Some(old)) = (ctx.config.prep.deck_preset, current)
        && want != old
    {
        ctx.prep.deck_preset_button = arrow(frame, mapper, boxes, want > old);
    }
}
