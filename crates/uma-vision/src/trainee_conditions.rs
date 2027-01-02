//! The list of active conditions on the trainee detail page.
use crate::color_probe::{hsv, samples};
use crate::{AnchoredRegion, OcrTextBox, is_green_button};
use uma_core::{AnchorZone, Frame, StageRect, ViewportMapper};

pub const CLUMSY: u8 = 6;
pub const CHARMING: u8 = 8;
pub const PRACTICE_GOOD: u8 = 10;
pub const PRACTICE_GREAT: u8 = 11;
pub const POSITIVE: u8 = 25;

/// Client names without the ring or place name that OCR cannot be trusted with.
const NAMES: [(&str, u8); 24] = [
    ("熬夜倾向", 1), ("爱偷懒", 2), ("皮肤粗糙", 3), ("长胖倾向", 4), ("偏头痛", 5),
    ("拙于练习", CLUMSY), ("才能出众", 7), ("惹人喜爱", CHARMING), ("引人瞩目", 9),
    ("善于练习", PRACTICE_GOOD), ("含苞待放", 12), ("灿然绽放", 13), ("与粉丝的约定", 14),
    ("仍在准备", 19), ("玻璃般的双腿", 20), ("风云诡谲", 21), ("英雄的光辉", 23),
    ("待春之蕾", 24), ("积极乐观", POSITIVE), ("幸运体质", 26), ("炽热誓言", 27),
    ("坚定不移的誓言", 28), ("钢铁之心的挑战者", 31), ("放松的心得", 32),
];
const TOPIC: (&str, u8) = ("热情领域", 100);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConditionPage {
    pub ids: Vec<u8>,
    pub at_top: bool,
    pub at_bottom: bool,
    /// Both ends of a drag that moves the list by less than its visible height.
    pub drag: [(i32, i32); 2],
}

fn region(mapper: &ViewportMapper, corners: [f64; 4]) -> Option<StageRect> {
    AnchoredRegion { corners, zone: AnchorZone::Center }.pixels(mapper)
}

/// `(at_top, at_bottom)`. A list that fits has no scroll bar.
fn scroll_ends(frame: &Frame, mapper: &ViewportMapper) -> Option<(bool, bool)> {
    const TOP: f64 = 0.5391;
    const STEP: f64 = 0.0078;
    let mut dark = [false; 40];
    for (i, dark) in dark.iter_mut().enumerate() {
        let y = TOP + i as f64 * STEP;
        let crop = AnchoredRegion { corners: [0.9645, y, 0.9695, y + STEP * 0.8], zone: AnchorZone::Center }
            .crop(frame, mapper)?;
        let (mut hits, mut total) = (0, 0);
        for rgb in samples(&crop) {
            hits += usize::from(hsv(rgb).v < 0.7);
            total += 1;
        }
        *dark = total > 0 && hits * 2 > total;
    }
    match (dark.iter().position(|&d| d), dark.iter().rposition(|&d| d)) {
        (Some(first), Some(last)) => Some((first <= 1, last >= 38)),
        _ => Some((true, true)),
    }
}

/// The name alone, or followed by a ring, a place or a topic. Both levels of
/// 善于练习 give `PRACTICE_GOOD`.
pub(crate) fn condition_id(text: &str) -> Option<u8> {
    NAMES.iter().chain([&TOPIC]).find(|(name, _)| {
        text.strip_prefix(name).is_some_and(|rest| {
            matches!(rest.chars().next(), None | Some('·' | '：' | ':' | '.'))
                || rest.chars().count() == 1 && !('\u{4e00}'..='\u{9fff}').contains(&rest.chars().next().unwrap_or('一'))
        })
    }).map(|&(_, id)| id)
}

pub(crate) fn mentions(line: &str, ids: &[u8]) -> bool {
    NAMES.iter().any(|(name, id)| ids.contains(id) && line.contains(name))
}

/// `None` while anything on the list is unread, so a missing entry never
/// passes for an inactive condition.
pub fn read_condition_page(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<ConditionPage> {
    read_condition_page_with_ocr(frame, mapper, boxes, None)
}

/// At small scales the detector includes the coloured margins above and below
/// a title. Recheck only named conditions, preserving the full line width.
fn condition_line(line: &OcrTextBox, read: impl FnOnce(StageRect) -> Option<OcrTextBox>) -> Option<&str> {
    if let Some(text) = line.confident_text(0.85) {
        return Some(text);
    }
    let text = line.text.trim();
    condition_id(text)?;
    let rect = line.rect_px;
    let inset = rect.height / 10;
    if inset == 0 { return None; }
    let checked = read(StageRect { y: rect.y.checked_add(inset)?, height: rect.height - 2 * inset, ..rect })?;
    (checked.confident_text(0.85)? == text).then_some(text)
}

/// The bundled alphabet lacks 谲. The detector may omit it or return
/// another character. A prefix alone must never identify a condition.
/// Only a condition card has two effect lines to corroborate its title.
/// Keep the event reader's exact name matching unchanged.
fn wind_card(
    lines: &[&OcrTextBox], height: u32, mut read: impl FnMut(StageRect) -> Option<OcrTextBox>,
) -> bool {
    let [name, first, last, ..] = lines else { return false };
    let text = name.text.trim();
    let rect = name.rect_px;
    let line_below = |a: StageRect, b: StageRect| {
        b.y.saturating_sub(a.y) > a.height / 2 && b.x.abs_diff(rect.x) <= rect.height / 2
    };
    if !line_below(rect, first.rect_px) || !line_below(first.rect_px, last.rect_px)
        || last.rect_px.y - rect.y >= height
        || last.confident_text(0.85) != Some("容易发生不好的事情")
        || !first.text.trim().starts_with("气脉")
    {
        return false;
    }
    // In the recorded list each line starts at the same inset. Retain its
    // height and trim only the coloured side margins on a second read.
    let mut check = |r: StageRect, expected: &str| {
        let dx = r.width / 24;
        let roi = StageRect { x: r.x + dx, width: r.width - 2 * dx, ..r };
        read(roi).is_some_and(|hit| hit.confident_text(0.85) == Some(expected))
    };
    let width = if text == "风云诡" { rect.width } else { rect.width * 3 / 4 };
    (name.confident_text(0.85) == Some("风云诡") || check(StageRect { width, ..rect }, "风云诡"))
        && (first.confident_text(0.85) == Some("气脉紊乱") || check(first.rect_px, "气脉紊乱"))
}

pub fn read_condition_page_with_ocr(
    frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox], ocr: Option<&crate::OcrEngine>,
) -> Option<ConditionPage> {
    let tabs = region(mapper, [0.03, 0.475, 0.34, 0.52])?;
    boxes.iter().find(|b| {
        b.centered_in(tabs) && b.confident_text(0.85).is_some_and(|t| t.split_whitespace().collect::<String>() == "状态")
            && is_green_button(frame, b.rect_px)
    })?;
    let list = region(mapper, [0.03, 0.53, 0.955, 0.868])?;
    let mut lines: Vec<&OcrTextBox> = boxes.iter()
        // A ring or scroll bar can leave a single stray glyph.
        .filter(|b| b.centered_in(list) && b.text.chars().filter(|c| ('\u{4e00}'..='\u{9fff}').contains(c)).count() >= 2)
        .collect();
    lines.sort_by_key(|b| b.rect_px.y);
    let (at_top, at_bottom) = scroll_ends(frame, mapper)?;
    let point = |y: f64| region(mapper, [0.4, y - 0.005, 0.6, y + 0.005])
        .map(|r| ((r.x + r.width / 2) as i32, (r.y + r.height / 2) as i32));
    let drag = [point(0.80)?, point(0.65)?];
    if let [only] = lines.as_slice() && only.confident_text(0.85) == Some("暂无内容") {
        return (at_top && at_bottom).then(|| ConditionPage { ids: Vec::new(), at_top, at_bottom, drag });
    }
    let card_height = list.height * 105 / 433;
    let mut cards: Vec<(u8, u32, Vec<&str>)> = Vec::new();
    let read = |rect| ocr?.recognize_roi(frame, rect).ok().flatten();
    let mut remaining = lines.as_slice();
    while let [line, rest @ ..] = remaining {
        let raw = line.text.trim();
        let text = if raw.starts_with("风云诡") && raw != "风云诡谲" && raw.chars().count() <= 4 {
            // The next page must show the whole card before it can count.
            if !at_bottom && rest.len() < 2 && line.rect_px.y + card_height > list.y + list.height
                && rest.iter().all(|b| b.text.trim().starts_with("气脉"))
            {
                break;
            }
            if !wind_card(remaining, card_height, read) { return None; }
            remaining = &rest[2..];
            "风云诡谲"
        } else {
            remaining = rest;
            condition_line(line, read)?
        };
        let y = line.rect_px.y;
        let title = condition_id(text);
        match (title, cards.last_mut()) {
            (Some(id), _) => cards.push((id, y, Vec::new())),
            (None, Some((_, top, body))) if y - *top < card_height => body.push(text),
            // The first card can lose its title above the edge once scrolled.
            (None, None) if !at_top => {}
            _ => return None,
        }
    }
    let count = cards.len();
    let mut ids = Vec::with_capacity(count);
    for (i, (id, _, body)) in cards.into_iter().enumerate() {
        ids.push(match id {
            PRACTICE_GOOD if body.iter().any(|t| t.contains("非常不易失败")) => PRACTICE_GREAT,
            PRACTICE_GOOD if body.iter().any(|t| t.contains("不易失败")) => PRACTICE_GOOD,
            // Its text is below the edge. The next page shows the whole card.
            PRACTICE_GOOD if i + 1 == count && !at_bottom => continue,
            PRACTICE_GOOD => return None,
            id => id,
        });
    }
    (!ids.is_empty()).then_some(ConditionPage { ids, at_top, at_bottom, drag })
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_core::PixelFormat;

    const W: u32 = 720;
    const H: u32 = 1280;

    fn page(lines: &[(&str, u32)], thumb: Option<(u32, u32)>) -> Option<ConditionPage> {
        let mut bytes = vec![241u8; (W * H * 4) as usize];
        let mut fill = |x: std::ops::Range<u32>, y: std::ops::Range<u32>, c: [u8; 4]| {
            for y in y {
                for x in x.clone() {
                    bytes[((y * W + x) * 4) as usize..][..4].copy_from_slice(&c);
                }
            }
        };
        fill(16..245, 618..656, [90, 180, 0, 255]);
        if let Some((a, b)) = thumb {
            fill(694..700, 690..1095, [210, 209, 218, 255]);
            fill(694..700, a..b, [123, 121, 139, 255]);
        }
        let frame = Frame { width: W, height: H, format: PixelFormat::Rgba8, frame_id: 1, captured_at_ms: 0, bytes: bytes.into() };
        let text = |text: &str, x, y, width| OcrTextBox {
            text: text.into(), confidence: 0.99, rect_px: StageRect { x, y, width, height: 26 },
        };
        let mut boxes = vec![text("状态", 100, 622, 68)];
        boxes.extend(lines.iter().map(|&(t, y)| text(t, 51, y, 200)));
        read_condition_page(&frame, &ViewportMapper::from_size(W, H).unwrap(), &boxes)
    }

    #[test]
    fn only_a_confident_second_read_of_the_same_status_can_confirm_a_weak_title() {
        let rect_px = StageRect { x: 30, y: 419, width: 61, height: 21 };
        let hit = |name: &str, confidence| OcrTextBox { text: name.to_owned(), confidence, rect_px };
        let weak = hit("引人瞩目", 0.82);
        assert_eq!(condition_line(&weak, |rect| {
            assert_eq!(rect, StageRect { y: 421, height: 17, ..rect_px });
            Some(hit("引人瞩目", 0.88))
        }), Some("引人瞩目"));
        for other in [None, Some(hit("惹人喜爱", 0.99)), Some(hit("引人目", 0.99)), Some(weak.clone())] {
            assert_eq!(condition_line(&weak, |_| other), None);
        }
        for text in ["暂无内容", "不易失败", "未知状态"] {
            assert_eq!(condition_line(&hit(text, 0.81), |_| unreachable!()), None);
        }
    }

    #[test]
    fn the_missing_glyph_needs_both_effect_lines_on_the_same_card() {
        let title = ("风云诡", 699);
        let first = ("气脉紊乱", 738);
        let last = ("容易发生不好的事情", 765);
        assert_eq!(condition_id(title.0), None);
        let read = page(&[title, first, last], None).unwrap();
        assert_eq!((read.ids, read.at_top, read.at_bottom), (vec![21], true, true));
        assert_eq!(page(&[title, first, last, ("积极乐观", 823)], None).unwrap().ids, [21, 25]);
        assert_eq!(page(&[("风云诡谲", 699)], None).unwrap().ids, [21]);
        assert_eq!(page(&[title], None), None);
        assert_eq!(page(&[("积极乐观", 650), title, first], None), None);
        assert_eq!(page(&[title, first], None), None);
        assert_eq!(page(&[title, (first.0, 700), (last.0, 701)], None), None);
        assert_eq!(page(&[title, ("积极乐观", 738), last], None), None);
        // Even a high average score for four glyphs is not a score for the prefix.
        assert_eq!(page(&[("风云诡调", 699), first, last], None), None);
        assert_eq!(page(&[title, first, ("容易发生好的事情", 765)], None), None);
        assert_eq!(page(&[title, first, (last.0, 825)], None), None);
        assert_eq!(page(&[("未知状态", 699), first, last], None), None);
        assert_eq!(page(&[title, first, ("积极乐观", 753), last], None), None);
    }

    #[test]
    fn a_cut_wind_card_needs_the_next_page_before_it_counts() {
        let header = ("风云诡调", 1069);
        let cards = [("积极乐观", 946), header];
        assert_eq!(page(&cards, None), None);
        let top = page(&cards, Some((690, 1040))).unwrap();
        assert_eq!((top.ids, top.at_bottom), (vec![POSITIVE], false));
        assert_eq!(page(&[("积极乐观", 701), ("风云诡调", 823)], Some((690, 1040))), None);
        let end = page(&[("积极乐观", 750), ("风云诡", 873), ("气脉紊乱", 912),
            ("容易发生不好的事情", 939)], Some((742, 1094))).unwrap();
        assert_eq!((end.ids, end.at_bottom), (vec![POSITIVE, 21], true));
    }

    #[test]
    fn weak_prefix_and_effect_need_independent_confirmation() {
        let label = |text: &str, y, confidence| OcrTextBox {
            text: text.into(), confidence, rect_px: StageRect { x: 38, y, width: 76, height: 24 },
        };
        let title = label("风云诡诵", 524, 0.83);
        let first = label("气脉素乱", 553, 0.86);
        let last = label("容易发生不好的事情", 574, 0.99);
        let check = |name, effect, confidence| wind_card(&[&title, &first, &last], 78, |r| {
            Some(label(if r.y == 524 { name } else { effect }, r.y, confidence))
        });
        assert!(check("风云诡", "气脉紊乱", 0.90));
        assert!(!check("风云诡", "气脉紊乱", 0.84));
        assert!(!check("风云", "气脉紊乱", 0.90));
        assert!(!check("风云诡", "气脉素乱", 0.90));
        let other = OcrTextBox { rect_px: StageRect { x: 210, ..last.rect_px }, ..last };
        assert!(!wind_card(&[&title, &first, &other], 78, |_| unreachable!()));
    }

    #[test]
    fn a_short_list_is_complete_and_the_two_practice_levels_differ() {
        assert!(page(&[("暂无内容", 880)], None).unwrap().ids.is_empty());
        let read = |effect| page(&[
            ("善于练习C", 701), ("就算是练习也不能疏于准备", 740), (effect, 764),
            ("惹人喜爱", 823), ("一起练习真开心呢！", 862), ("可以和训练对手变得更要好", 888),
        ], None);
        let good = read("训练不易失败").unwrap();
        assert_eq!((good.ids, good.at_top, good.at_bottom), (vec![PRACTICE_GOOD, CHARMING], true, true));
        assert_eq!(read("训练非常不易失败").unwrap().ids, [PRACTICE_GREAT, CHARMING]);
        assert_eq!(read("训练"), None);
        assert_eq!(page(&[("灿然绽放", 701), ("训练不易失败", 764)], None).unwrap().ids, [13]);
    }

    #[test]
    fn unknown_entries_are_unread_and_a_cut_first_card_is_allowed_only_when_scrolled() {
        assert_eq!(page(&[("没见过的状态", 701), ("说明文字", 740)], None), None);
        assert_eq!(page(&[("幸运体质", 701), ("今天好像运气不错！", 740), ("没见过的状态", 823)], None), None);
        let top = page(&[("积极乐观", 946), ("善于练习", 1069)], Some((690, 1040))).unwrap();
        assert_eq!((top.ids, top.at_top, top.at_bottom), (vec![POSITIVE], true, false));
        let end = page(&[("训练不易失败", 700), ("幸运体质", 760)], Some((742, 1094))).unwrap();
        assert_eq!((end.ids, end.at_top, end.at_bottom), (vec![26], false, true));
        assert_eq!(page(&[("训练不易失败", 700), ("幸运体质", 760)], None), None);
    }
}
