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
    for line in lines {
        let text = condition_line(line, |rect| ocr?.recognize_roi(frame, rect).ok().flatten())?;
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
