//! Running-style evidence from the paddock bar and the change-strategy picker.
use crate::color_probe::hsv;
use crate::paddock_and_evo::{CARD_WHITE, crop_cov};
use crate::region::Crop;
use crate::{
    AnchoredRegion, ColorMarker, HsvRange, ObservedPaddock, OcrEngine, OcrTextBox, is_green_button,
};
use uma_core::RunningStyle::{End, Front, Late, Pace, Runaway};
use uma_core::{AnchorZone, Frame, PixelFormat, RunningStyle, StageRect, ViewportMapper};

const STYLES: [RunningStyle; 5] = [Runaway, Front, Pace, Late, End];
const LABELS: &[(&str, RunningStyle)] = &[
    ("大差距领跑", Runaway),
    ("大逃", Runaway),
    ("大领跑", Runaway),
    ("领跑", Front),
    ("逃", Front),
    ("跟前", Pace),
    ("先行", Pace),
    ("居中", Late),
    ("差", Late),
    ("后追", End),
    ("追", End),
];

fn region(mapper: &ViewportMapper, corners: [f64; 4]) -> Option<StageRect> {
    AnchoredRegion {
        corners,
        zone: AnchorZone::Scale,
    }
    .pixels(mapper)
}

fn center(r: StageRect) -> (i32, i32) {
    ((r.x + r.width / 2) as i32, (r.y + r.height / 2) as i32)
}

#[derive(Clone, Copy)]
struct Label {
    style: RunningStyle,
    rect: StageRect,
}

// A long name may be split between neighboring boxes or wrapped onto two lines.
// Only join fragments that form a prefix of an exact label.
fn adjacent(a: StageRect, b: StageRect) -> bool {
    let gap = a.height.min(b.height);
    let (ax, ay) = center(a);
    let (bx, by) = center(b);
    (bx > ax && ay.abs_diff(by) <= gap / 2 && b.x.saturating_sub(a.x + a.width) <= gap)
        || (by > ay && ax.abs_diff(bx) <= gap && b.y.saturating_sub(a.y + a.height) <= gap / 2)
}

fn strip_grade_suffix(text: &str) -> &str {
    let bytes = text.as_bytes();
    if bytes.len() > 1 && matches!(bytes.last(), Some(b'S' | b'A'..=b'G')) {
        &text[..text.len() - 1]
    } else {
        text
    }
}

fn split_merged_labels(text: &str, rect: StageRect) -> Option<Vec<(String, StageRect)>> {
    if LABELS.iter().any(|(s, _)| *s == text || s.starts_with(text)) {
        return None;
    }
    let mut matched = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let &(name, _) = LABELS
            .iter()
            .filter(|(s, _)| s.chars().count() >= 2)
            .find(|(s, _)| rest.starts_with(s))?;
        matched.push(name);
        rest = &rest[name.len()..];
    }
    if matched.len() < 2 {
        return None;
    }
    let total_chars: usize = matched.iter().map(|s| s.chars().count()).sum();
    let mut out = Vec::with_capacity(matched.len());
    let mut used = 0usize;
    for name in matched {
        let chars = name.chars().count();
        let x0 = rect.x + (rect.width as usize * used / total_chars) as u32;
        used += chars;
        let x1 = rect.x + (rect.width as usize * used / total_chars) as u32;
        out.push((
            name.to_owned(),
            StageRect { x: x0, width: x1.saturating_sub(x0).max(1), ..rect },
        ));
    }
    Some(out)
}

fn labels_in(boxes: &[OcrTextBox], area: StageRect, strip_grade: bool) -> Option<Vec<Label>> {
    let mut parts = Vec::new();
    for b in boxes.iter().filter(|b| b.centered_in(area)) {
        let raw: String = b.text.chars().filter(|c| !c.is_whitespace()).collect();
        let text = if strip_grade {
            strip_grade_suffix(&raw).to_owned()
        } else {
            raw
        };
        if !text.is_empty()
            && text
                .chars()
                .all(|c| LABELS.iter().any(|(name, _)| name.contains(c)))
        {
            b.confident_text(0.80)?;
            if !strip_grade
                && let Some(split) = split_merged_labels(&text, b.rect_px)
            {
                parts.extend(split);
            } else {
                parts.push((text, b.rect_px));
            }
        }
    }
    parts.sort_by_key(|(_, r)| (r.y, r.x));
    let mut labels = Vec::<Label>::new();
    while let Some(i) = parts
        .iter()
        .position(|(t, _)| LABELS.iter().any(|(s, _)| s.starts_with(t) && *s != t))
    {
        let (mut text, mut rect) = parts.remove(i);
        while !LABELS.iter().any(|(s, _)| *s == text) {
            let mut next = parts.iter().enumerate().filter(|(_, (t, r))| {
                adjacent(rect, *r)
                    && LABELS.iter().any(|(s, _)| {
                        s.strip_prefix(&text)
                            .is_some_and(|tail| tail.starts_with(t))
                    })
            });
            let (j, _) = next.next()?;
            if next.next().is_some() {
                return None;
            }
            let (suffix, r) = parts.remove(j);
            text.push_str(&suffix);
            let x = rect.x.min(r.x);
            let y = rect.y.min(r.y);
            rect = StageRect {
                x,
                y,
                width: (rect.x + rect.width).max(r.x + r.width) - x,
                height: (rect.y + rect.height).max(r.y + r.height) - y,
            };
        }
        parts.push((text, rect));
    }
    parts.sort_by_key(|(_, r)| r.x);
    for (text, rect) in parts {
        let &(_, style) = LABELS.iter().find(|(s, _)| *s == text)?;
        if labels.iter().any(|l| l.style == style)
            || labels
                .last()
                .is_some_and(|l| l.rect.x + l.rect.width > rect.x)
        {
            return None;
        }
        labels.push(Label { style, rect });
    }
    Some(labels)
}

fn picker_labels(boxes: &[OcrTextBox], body: StageRect) -> Option<(Vec<Label>, u32)> {
    let labels = labels_in(boxes, body, true)?;
    let required = match labels.len() {
        4 => &STYLES[1..],
        5 => &STYLES[..],
        _ => return None,
    };
    // Distinct labels must describe one row. A clipped five-tile row must
    // not count as a centered four-tile picker with Runaway locked.
    let first = labels.first()?.rect;
    let last = labels.last()?.rect;
    let span = center(last).0.abs_diff(center(first).0);
    let pitch = span / (labels.len() as u32 - 1);
    if !required
        .iter()
        .all(|s| labels.iter().any(|l| l.style == *s))
        || (center(first).0 + center(last).0).abs_diff(2 * center(body).0) >= pitch / 2
        || labels.iter().any(|l| {
            center(l.rect).1.abs_diff(center(first).1) > first.height.max(l.rect.height) / 2
        })
        || labels
            .windows(2)
            .any(|pair| center(pair[0].rect).0.abs_diff(center(pair[1].rect).0) < pitch * 2 / 3)
    {
        return None;
    }
    Some((labels, pitch))
}

// Look for broad green strokes or symmetric corner brackets on both sides of
// the label center, clamped inside this tile's own column pitch so neighboring
// tiles or the green confirmation button never leak into selection evidence.
fn highlighted(frame: &Frame, rect: StageRect, body: StageRect, pitch: u32) -> Option<bool> {
    const GREEN: HsvRange = HsvRange {
        hue_deg: [65.0, 125.0],
        saturation: [0.45, 1.0],
        value: [0.65, 1.0],
    };
    let cx = rect.x + rect.width / 2;
    let cy = rect.y + rect.height / 2;
    let radius = (rect.height * 2).min(body.height / 4);
    let y = cy.saturating_sub(radius).max(body.y);
    let bottom = (cy + radius + 1).min(body.y + body.height);
    let max_half = (pitch / 2).saturating_sub(4).max(rect.width / 2);
    let half_w = (rect.width * 4 / 5).min(max_half).max(rect.width / 2);
    let x0 = cx.saturating_sub(half_w).max(body.x);
    let x1 = cx.saturating_add(half_w).min(body.x + body.width);
    let tile_w = x1.saturating_sub(x0).max(1);
    let crop = Crop::new(
        frame,
        StageRect {
            x: x0,
            y,
            width: tile_w,
            height: bottom - y,
        },
    )?;
    let green_row = |row| {
        (0..16)
            .filter(|&i| {
                let x = (rect.x.saturating_sub(x0) + (2 * i + 1) * rect.width / 32).min(tile_w - 1);
                GREEN.contains(hsv(crop.rgb(x, row - y)))
            })
            .count()
            >= 10
    };
    let bracket_row = |row| {
        (0..16)
            .filter(|&i| {
                let x = (2 * i + 1) * tile_w / 32;
                GREEN.contains(hsv(crop.rgb(x, row - y)))
            })
            .count()
            >= 4
    };
    let inset = (rect.height / 4).max(1);
    let upper_end = cy.saturating_sub(inset);
    let lower_start = (cy + inset).min(bottom);
    let solid = (y..=upper_end).any(green_row) && (lower_start..bottom).any(green_row);
    let brackets = (y..=upper_end).any(bracket_row) && (lower_start..bottom).any(bracket_row);
    Some(solid || brackets)
}

fn selected_style(
    frame: &Frame,
    mapper: &ViewportMapper,
    labels: &[Label],
    body: StageRect,
    pitch: u32,
    markers: Option<&[ColorMarker]>,
) -> Option<RunningStyle> {
    let mut active = None;
    for (i, label) in labels.iter().enumerate() {
        let (style, on) = match markers {
            Some(m) => (
                STYLES[STYLES.len() - m.len() + i],
                m[i].observe(frame, mapper)?,
            ),
            None => (label.style, highlighted(frame, label.rect, body, pitch)?),
        };
        if on && active.replace(style).is_some() {
            return None;
        }
    }
    active
}

fn parse_runner_count(text: &str) -> Option<u8> {
    let digits = text.trim().strip_suffix('人')?.trim();
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse::<u8>().ok().filter(|&n| n <= 18))
        .flatten()
}

fn runner_count(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    ocr: Option<&OcrEngine>,
    cx: f64,
    scale: f64,
) -> Option<u8> {
    let area = region(
        mapper,
        [cx - 0.042 * scale, 0.540, cx + 0.043 * scale, 0.578],
    )?;
    boxes
        .iter()
        .filter(|b| b.centered_in(area))
        .filter_map(|b| {
            b.confident_text(0.60)
                .and_then(parse_runner_count)
                .map(|n| (b.confidence, n))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, n)| n)
        .or_else(|| {
            let roi = region(
                mapper,
                [cx - 0.032 * scale, 0.542, cx + 0.038 * scale, 0.568],
            )?;
            ocr?.recognize_roi(frame, roi)
                .ok()
                .flatten()
                .and_then(|b| b.confident_text(0.60).and_then(parse_runner_count))
        })
}

// The five count cells can establish the layout even when OCR misses
// the long Runaway label. Require five distinct, evenly spaced positions.
fn five_counts(mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<[f64; 5]> {
    let bar = region(mapper, [0.55, 0.540, 0.975, 0.578])?;
    let mut counts: [f64; 5] = boxes
        .iter()
        .filter(|b| {
            b.centered_in(bar)
                && b.confident_text(0.60)
                    .and_then(parse_runner_count)
                    .is_some()
        })
        .map(|b| normalized_x(mapper, b.rect_px))
        .collect::<Vec<_>>()
        .try_into()
        .ok()?;
    counts.sort_by(|a, b| b.total_cmp(a));
    counts
        .windows(2)
        .all(|p| (0.05..=0.085).contains(&(p[0] - p[1])))
        .then_some(counts)
}

fn normalized_x(mapper: &ViewportMapper, rect: StageRect) -> f64 {
    (f64::from(center(rect).0) - f64::from(mapper.stage.x)) / f64::from(mapper.stage.width)
}

const FOUR: [(RunningStyle, f64); 4] = [(Front, 0.917), (Pace, 0.834), (Late, 0.751), (End, 0.668)];
const FIVE: [f64; 5] = [0.9253, 0.8589, 0.7925, 0.7261, 0.6597];

fn bar_highlight(
    frame: &Frame,
    mapper: &ViewportMapper,
    centers: &[(RunningStyle, f64)],
    scale: f64,
) -> Option<RunningStyle> {
    let mut scores = Vec::new();
    for &(style, cx) in centers {
        let r = region(
            mapper,
            [cx - 0.032 * scale, 0.512, cx + 0.032 * scale, 0.556],
        )?;
        scores.push((style, crop_cov(frame, r, CARD_WHITE)));
    }
    scores.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (current_style, best_cov) = scores[0];
    if best_cov < 0.20 || best_cov - scores[1].1 < 0.10 {
        return None;
    }
    Some(current_style)
}

/// Only for a main view with sparse labels and a verified picker in this race.
pub fn read_bar_with_picker(frame: &Frame, has_runaway: bool) -> Option<RunningStyle> {
    let mapper = match frame.format {
        PixelFormat::Rgba8 => ViewportMapper::detect_from_rgba(frame.width, frame.height, &frame.bytes),
        PixelFormat::Bgr8 => ViewportMapper::from_size(frame.width, frame.height),
    }
    .ok()?;
    read_bar_with_picker_mapped(frame, &mapper, has_runaway)
}

/// Read the sparse bar with this frame's verified playfield and the race's picker layout.
pub fn read_bar_with_picker_mapped(
    frame: &Frame,
    mapper: &ViewportMapper,
    has_runaway: bool,
) -> Option<RunningStyle> {
    if has_runaway {
        let centers = std::array::from_fn::<_, 5, _>(|i| (STYLES[i], FIVE[i]));
        bar_highlight(frame, mapper, &centers, 0.8)
    } else {
        bar_highlight(frame, mapper, &FOUR, 1.0)
    }
}

fn main_view(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    ocr: Option<&OcrEngine>,
) -> Option<ObservedPaddock> {
    let change = region(mapper, [0.65, 0.545, 0.95, 0.620])?;
    let button = boxes.iter().find(|b| {
        b.centered_in(change)
            && b.confident_text(0.85) == Some("更改战术")
            && is_green_button(frame, b.rect_px)
    })?;
    let labels = labels_in(boxes, region(mapper, [0.55, 0.49, 0.975, 0.556])?, false)?;
    let counts = five_counts(mapper, boxes);
    // A Front label distinguishes the two layouts only near its own center.
    // The two rightmost runner counts alone can belong to either layout.
    let front = labels.iter().find(|l| l.style == Front).map(|l| normalized_x(mapper, l.rect));
    let five = counts.is_some() || labels.iter().any(|l| l.style == Runaway)
        || front.is_some_and(|x| (x - FIVE[1]).abs() < 0.02);
    // An isolated "Front" at the right edge might be a clipped Runaway.
    let four = front.is_some_and(|x| (x - FOUR[0].1).abs() < 0.02)
        && labels.iter().any(|l| l.style == Pace && (normalized_x(mapper, l.rect) - FOUR[1].1).abs() < 0.02);
    if !five && !four {
        // Preserve the verified change button. Auto is never a concrete readback.
        return Some(ObservedPaddock::PaddockView {
            current_style: RunningStyle::Auto,
            front_runners: None,
            change_button: center(button.rect_px),
        });
    }
    let mut centers = if five {
        let xs = counts.unwrap_or(FIVE);
        STYLES.into_iter().zip(xs).collect::<Vec<_>>()
    } else {
        FOUR.to_vec()
    };
    let scale = if five { 0.8 } else { 1.0 };
    for label in labels {
        let x = normalized_x(mapper, label.rect);
        let (_, cx) = centers.iter_mut().find(|(s, _)| *s == label.style)?;
        if (x - *cx).abs() > 0.042 * scale {
            return None;
        }
        if five && counts.is_none() {
            *cx = x;
        }
    }
    let current_style = bar_highlight(frame, mapper, &centers, scale)?;
    let count = |i: usize| runner_count(frame, mapper, boxes, ocr, centers[i].1, scale);
    let front_runners = if five {
        count(0)
            .zip(count(1))
            .and_then(|(a, b)| a.checked_add(b))
            .filter(|&n| n <= 18)
    } else {
        count(0)
    };
    Some(ObservedPaddock::PaddockView {
        current_style,
        front_runners,
        change_button: center(button.rect_px),
    })
}

/// Observe the main paddock or a complete four/five-button picker. Marker
/// order is [Runaway,] Front, Pace, Late, End. A supplied matching-size
/// calibration is authoritative, including unreadable or ambiguous results.
pub fn observe_paddock_with_calibration(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    ocr: Option<&OcrEngine>,
    picker_markers: Option<&[ColorMarker; 4]>,
    picker_markers_5: Option<&[ColorMarker; 5]>,
) -> Option<ObservedPaddock> {
    let header = region(mapper, [0.15, 0.22, 0.85, 0.46])?;
    if !boxes.iter().any(|b| {
        b.centered_in(header) && matches!(b.confident_text(0.85), Some("战术" | "更改战术" | "战术变更"))
    }) {
        return main_view(frame, mapper, boxes, ocr);
    }
    let ok = region(mapper, [0.48, 0.62, 0.94, 0.78])?;
    let confirm = boxes.iter().find(|b| {
        b.centered_in(ok)
            && b.confident_text(0.85) == Some("确定")
            && is_green_button(frame, b.rect_px)
    })?;
    let body = region(mapper, [0.06, 0.45, 0.94, 0.68])?;
    let (labels, pitch) = picker_labels(boxes, body)?;
    let markers = if labels.len() == 5 {
        picker_markers_5.map(|m| m.as_slice())
    } else {
        picker_markers.map(|m| m.as_slice())
    };
    Some(ObservedPaddock::StyleModal {
        selected_style: selected_style(frame, mapper, &labels, body, pitch, markers),
        style_buttons: labels.iter().map(|l| (l.style, center(l.rect))).collect(),
        confirm_button: center(confirm.rect_px),
    })
}
