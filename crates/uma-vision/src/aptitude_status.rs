//! Native-pixel reads from a single frame and its full PP-OCRv4 pass.
//! Use complete OCR for panel identification: missing veteran tabs are negative evidence.

use uma_core::{AptitudeGrade, Frame, ObservedFullAptitudes, SceneId, StageRect};

use crate::color_probe::{hsv, samples};
use crate::region::Crop;
use crate::universal_modal::{any_contains, unique_label};
use crate::{HsvColor, OcrTextBox, is_white_button};

const LABEL: f32 = 0.85;
const VALUE: f32 = 0.90;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TraineeStatus {
    pub grades: ObservedFullAptitudes,
    /// Speed, stamina, power, guts and wisdom, in display order.
    pub five_status: [Option<u16>; 5],
    /// Game scale 1..=5.
    pub mood: Option<u8>,
    pub close_button: Option<(i32, i32)>,
}

/// Read independently visible rows. A partial grid alone does not identify a modal.
pub fn read_aptitude_grid(frame: &Frame, boxes: &[OcrTextBox]) -> ObservedFullAptitudes {
    Grid::locate(frame, boxes).map_or_else(Default::default, |grid| grid.read())
}

/// The three headings must be present even when the close button is unreadable.
pub fn read_trainee_status(frame: &Frame, boxes: &[OcrTextBox]) -> Option<TraineeStatus> {
    read_trainee_status_with_ocr(frame, boxes, None)
}

pub fn read_trainee_status_with_ocr(
    frame: &Frame,
    boxes: &[OcrTextBox],
    ocr: Option<&crate::OcrEngine>,
) -> Option<TraineeStatus> {
    let mut grid = Grid::locate(frame, boxes)?;
    grid.ocr = ocr;
    let [Some(surface), Some(_), Some(strategy)] = grid.headings else {
        return None;
    };
    if any_contains(boxes, LABEL, &["开始养成", "养成开始", "养成确认"]) {
        return None;
    }
    let close_button = unique_label(boxes, VALUE, |b, text| {
        let r = b.rect_px;
        text == "关闭"
            && inside(frame, r)
            && r.y > bottom(strategy)
            && cy(r) >= frame.height * 3 / 4
            && is_white_button(frame, r)
    })
    .map(|b| (cx(b.rect_px) as i32, cy(b.rect_px) as i32));
    let top: Vec<_> = boxes
        .iter()
        .filter(|b| inside(frame, b.rect_px) && cy(b.rect_px) < surface.y)
        .collect();
    Some(TraineeStatus {
        grades: grid.read(),
        five_status: [
            &["速度"][..],
            &["耐力", "持久力"],
            &["力量"],
            &["毅力", "根性"],
            &["智力", "贤明"],
        ]
        .map(|names| read_stat(frame, &top, names, ocr)),
        mood: read_mood(&top),
        close_button,
    })
}

/// Passive seed only on a recognized prep confirmation. No modal or input is needed.
pub fn read_prep_confirm_aptitudes(
    scene: SceneId,
    frame: &Frame,
    boxes: &[OcrTextBox],
) -> Option<ObservedFullAptitudes> {
    if scene != SceneId::PrepConfirm || any_contains(boxes, LABEL, &["能力详情"]) {
        return None;
    }
    let grades = read_aptitude_grid(frame, boxes);
    (grades != ObservedFullAptitudes::default()).then_some(grades)
}

fn cx(r: StageRect) -> u32 {
    r.x.saturating_add(r.width / 2)
}
fn cy(r: StageRect) -> u32 {
    r.y.saturating_add(r.height / 2)
}
fn right(r: StageRect) -> u32 {
    r.x.saturating_add(r.width)
}
fn bottom(r: StageRect) -> u32 {
    r.y.saturating_add(r.height)
}

fn inside(frame: &Frame, r: StageRect) -> bool {
    r.width > 0
        && r.height > 0
        && r.x > 0
        && r.y > 0
        && right(r) < frame.width
        && bottom(r) < frame.height
}

fn aligned(row: StageRect, item: StageRect) -> bool {
    cy(row).abs_diff(cy(item)) <= row.height / 2
}

fn veteran_tab(b: &OcrTextBox) -> bool {
    // Even a weak tab hit vetoes the read. PP-OCR can space out the tab caption.
    let text = b.text.trim();
    let compact;
    let text = if text.contains(char::is_whitespace) {
        compact = text.split_whitespace().collect::<String>();
        compact.as_str()
    } else {
        text
    };
    text.contains("养成信息") || text.contains("因子")
}

struct Grid<'a> {
    frame: &'a Frame,
    boxes: &'a [OcrTextBox],
    headings: [Option<StageRect>; 3],
    ocr: Option<&'a crate::OcrEngine>,
}

impl<'a> Grid<'a> {
    fn locate(frame: &'a Frame, boxes: &'a [OcrTextBox]) -> Option<Self> {
        if frame.bytes.len() < frame.expected_byte_len()? || boxes.iter().any(veteran_tab) {
            return None;
        }
        let headings = [
            &["场地适应性"][..],
            &["距离适应性"],
            &["跑法适应性", "脚质适应性"],
        ]
        .map(|names| {
            let r = unique_label(boxes, LABEL, |_, t| {
                names
                    .iter()
                    .any(|name| t.chars().filter(|c| !c.is_whitespace()).eq(name.chars()))
            })?
            .rect_px;
            inside(frame, r).then_some(r)
        });
        // Overlapping row bands could assign one badge to two different rows.
        if !headings
            .iter()
            .flatten()
            .is_sorted_by(|a, b| bottom(**a) <= b.y)
        {
            return None;
        }
        Some(Self {
            frame,
            boxes,
            headings,
            ocr: None,
        })
    }

    fn read(&self) -> ObservedFullAptitudes {
        ObservedFullAptitudes {
            surface: self.row(0, ["草地", "泥地"]),
            distance: self.row(1, ["短距离", "英里", "中距离", "长距离"]),
            strategy: self.row(2, ["领跑", "跟前", "居中", "后追"]),
        }
    }

    fn row<const N: usize>(&self, index: usize, names: [&str; N]) -> [Option<u8>; N] {
        let Some(row) = self.headings[index] else {
            return [None; N];
        };
        let in_row = |b: &OcrTextBox| aligned(row, b.rect_px) && cx(b.rect_px) > right(row);
        if self
            .boxes
            .iter()
            .any(|b| in_row(b) && !inside(self.frame, b.rect_px))
        {
            return [None; N];
        }
        let labels = names.map(|name| {
            unique_label(self.boxes, LABEL, |b, text| {
                in_row(b) && text.starts_with(name)
            })
        });
        if !labels
            .iter()
            .flatten()
            .is_sorted_by(|a, b| cx(a.rect_px) < cx(b.rect_px))
        {
            return [None; N];
        }
        std::array::from_fn(|i| {
            let label = labels[i]?;
            let r = label.rect_px;
            let suffix = label.text.trim().strip_prefix(names[i])?.trim();
            // Bound the search by the next label AND local font size, so dropping
            // a label cannot shift its grade into an empty preceding cell.
            let end = labels[i + 1..]
                .iter()
                .flatten()
                .next()
                .map_or(self.frame.width, |b| b.rect_px.x)
                .min(right(r).saturating_add(2 * r.height));
            let mut nearby = self
                .boxes
                .iter()
                .filter(|b| in_row(b) && (right(r)..end).contains(&cx(b.rect_px)));
            let (text, badge) = if suffix.is_empty() {
                let glyph = nearby.next()?;
                let detected = glyph.confident_text(0.0)?;
                if let Some(text) = glyph.confident_text(0.75).filter(|s| grade_letter(s).is_some()) {
                    (text, glyph.rect_px)
                } else {
                    // A clipped letter can be decoded as a digit or CJK glyph.
                    // Use the complete badge cell and its color. A conflicting
                    // *valid* grade still vetoes the read.
                    let rect = StageRect {
                        x: cx(glyph.rect_px).checked_sub(r.height / 2)?,
                        y: cy(glyph.rect_px).checked_sub(r.height / 2)?,
                        width: r.height,
                        height: r.height,
                    };
                    if rect.x < right(r) || right(rect) > end {
                        return None;
                    }
                    let strong = self.ocr?.recognize_roi(self.frame, rect).ok()??;
                    let text = strong.confident_text(VALUE)?;
                    if grade_letter(detected).is_some() && detected != text {
                        return None;
                    }
                    return nearby.next().is_none().then(|| corroborate(self.frame, rect, text)).flatten();
                }
            } else {
                // The recognizer sometimes emits a label and its trailing grade as one box.
                label.confident_text(VALUE)?;
                let width = r
                    .height
                    .min(r.width / (names[i].chars().count() as u32 + 1));
                (
                    suffix,
                    StageRect {
                        x: right(r) - width,
                        width,
                        ..r
                    },
                )
            };
            if nearby.next().is_some()
                || badge.width > 2 * badge.height
                || badge.width < badge.height.div_ceil(2)
                || badge.height < r.height / 2
                || badge.height > 2 * r.height
            {
                return None;
            }
            corroborate(self.frame, badge, text)
        })
    }
}

fn badge_color(c: HsvColor) -> Option<AptitudeGrade> {
    use AptitudeGrade::*;
    // Verified against live 4K CN (2160x3840) badge pixels:
    // S=gold (~41.5°), A=orange (~24.8°), B=pink/rose (~341.8°),
    // C=green (~115°), D=cyan (~197°), E=violet (~285.3°), F=indigo (~245.5°), G=grey.
    if c.s <= 0.14 && (0.30..=0.82).contains(&c.v) {
        return Some(G);
    }
    if c.s < 0.28 || c.v < 0.45 {
        return None;
    }
    match c.h_deg {
        33.5..=58.0 => Some(S),
        12.0..=33.0 => Some(A),
        322.0..=360.0 | 0.0..=10.0 => Some(B),
        80.0..=156.0 => Some(C),
        172.0..=222.0 => Some(D),
        265.0..=308.0 => Some(E),
        228.0..=260.0 => Some(F),
        _ => None,
    }
}

fn grade_letter(text: &str) -> Option<AptitudeGrade> {
    use AptitudeGrade::*;
    Some(match text {
        "S" => S,
        "A" => A,
        "B" => B,
        "C" => C,
        "D" => D,
        "E" => E,
        "F" => F,
        "G" => G,
        _ => return None,
    })
}

fn corroborate(frame: &Frame, badge: StageRect, text: &str) -> Option<u8> {
    let grade = grade_letter(text)?;
    // White strokes and margins are neutral. Require at least 1/5 of the
    // 32 x 16 lattice and at least 80% of the classified badge pixels.
    let crop = Crop::new(frame, badge)?;
    let (mut matching, mut other) = (0, 0);
    for color in samples(&crop).filter_map(|rgb| badge_color(hsv(rgb))) {
        if color == grade {
            matching += 1;
        } else {
            other += 1;
        }
    }
    (matching * 5 >= 32 * 16 && matching >= 4 * other).then_some(grade.as_u8())
}

/// A value may share the label's text box. Otherwise require a single nearby
/// value in the appropriate direction, ignoring stat ranks and "/cap" boxes.
fn field<'a>(
    top: &[&'a OcrTextBox],
    names: &[&str],
    candidate: impl Fn(StageRect, StageRect, &str) -> bool,
) -> Option<&'a str> {
    let mut labels = top.iter().filter_map(|b| {
        let t = b.confident_text(LABEL)?;
        let tail = names.iter().find_map(|name| t.strip_prefix(name))?;
        Some((*b, tail.trim_start_matches([' ', ':', '：'])))
    });
    let (label, tail) = labels.next()?;
    if labels.next().is_some() {
        return None;
    }
    let mut hits = top.iter().filter_map(|b| {
        let t = b.confident_text(VALUE)?;
        candidate(label.rect_px, b.rect_px, t).then_some(t)
    });
    if !tail.is_empty() {
        return (hits.next().is_none() && label.confident_text(VALUE).is_some()).then_some(tail);
    }
    let t = hits.next()?;
    hits.next().is_none().then_some(t)
}

fn read_stat(
    frame: &Frame,
    top: &[&OcrTextBox],
    names: &[&str],
    ocr: Option<&crate::OcrEngine>,
) -> Option<u16> {
    if let Some(text) = field(top, names, |r, v, t| {
        cx(r).abs_diff(cx(v)) <= r.height
            && (bottom(r)..=bottom(r) + 2 * r.height).contains(&cy(v))
            && t.as_bytes()[0].is_ascii_digit()
    }) {
        let value = text.split_once('/').map_or(text, |(value, _)| value).trim();
        if value.bytes().all(|b| b.is_ascii_digit())
            && let Some(parsed) = value.parse().ok().filter(|n| (1..=3000).contains(n))
        {
            return Some(parsed);
        }
    }
    read_stat_above_cap(frame, top, names, ocr?)
}

/// On the TraineeStatus modal, full-frame OCR frequently merges the colored rank badge
/// (`UD3`/`S`/`UG3`/`A`) into the adjacent stat digits. The `/cap` line directly below the
/// digits aligns horizontally with the digits alone; re-reading that clean band at native
/// resolution isolates the digits without guessing or stripping prefixes.
fn read_stat_above_cap(
    frame: &Frame,
    top: &[&OcrTextBox],
    names: &[&str],
    ocr: &crate::OcrEngine,
) -> Option<u16> {
    let mut labels = top.iter().filter(|b| {
        b.confident_text(LABEL)
            .is_some_and(|t| names.contains(&t))
    });
    let label = *labels.next()?;
    if labels.next().is_some() {
        return None;
    }
    let lr = label.rect_px;
    let mut caps = top.iter().filter(|b| {
        let r = b.rect_px;
        cx(lr).abs_diff(cx(r)) <= lr.height * 2
            && r.y >= bottom(lr)
            && cy(r) <= bottom(lr).saturating_add(4 * lr.height)
            && b.confident_text(VALUE).is_some_and(|t| {
                t.strip_prefix('/')
                    .map(str::trim)
                    .is_some_and(|d| !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit())
                        && d.parse::<u16>().is_ok_and(|v| (100..=3000).contains(&v)))
            })
    });
    let cap = caps.next()?.rect_px;
    if caps.next().is_some() {
        return None;
    }
    let band = StageRect {
        x: cap.x,
        y: bottom(lr),
        width: cap.width,
        height: cap.y.saturating_sub(bottom(lr)),
    };
    if !inside(frame, band) {
        return None;
    }
    let roi = tight_stat_band(frame, band).unwrap_or(band);
    let hit = ocr.recognize_roi(frame, roi).ok()??;
    let text = hit.confident_text(VALUE)?;
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|n| (1..=3000).contains(n))
}

fn tight_stat_band(frame: &Frame, band: StageRect) -> Option<StageRect> {
    let crop = Crop::new(frame, band)?;
    let (mut count, mut min_x, mut min_y, mut max_x, mut max_y) =
        (0u32, band.width, band.height, 0u32, 0u32);
    for y in 0..band.height {
        for x in 0..band.width {
            if hsv(crop.rgb(x, y)).v <= 0.74 {
                count += 1;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    let area = band.width.saturating_mul(band.height);
    if count == 0 || count.saturating_mul(200) < area {
        return None;
    }
    let ih = (max_y - min_y + 1).max(1);
    let pad_x = (ih / 3).max(4);
    let pad_y = (ih / 4).max(3);
    let x0 = band.x + min_x.saturating_sub(pad_x);
    let y0 = band.y + min_y.saturating_sub(pad_y);
    let x1 = (band.x + max_x + 1 + pad_x).min(right(band));
    let y1 = (band.y + max_y + 1 + pad_y).min(bottom(band));
    Some(StageRect {
        x: x0,
        y: y0,
        width: x1.saturating_sub(x0).max(1),
        height: y1.saturating_sub(y0).max(1),
    })
}

fn read_mood(top: &[&OcrTextBox]) -> Option<u8> {
    let text = field(top, &["干劲", "心情"], |r, v, _| {
        aligned(r, v) && (right(r)..=right(r) + 3 * r.height).contains(&cx(v))
    })?;
    match text {
        "1" | "极差" | "绝不调" => Some(1),
        "2" | "不佳" | "不调" => Some(2),
        "3" | "普通" => Some(3),
        "4" | "良好" | "好调" => Some(4),
        "5" | "极佳" | "绝佳" | "绝好调" => Some(5),
        _ => None,
    }
}
