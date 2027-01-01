//! The five sport cards of the UAF training page. A selected or linked card sits
//! higher than its neighbours, so every reading hangs from the card's own level label.
use super::*;
use super::gain::{bubble_gain, find_bubble, gain, line_of};
use crate::color_probe::HsvRange;
use uma_core::StageRect;

/// The level label locates a card even when its digits are not confident enough to use.
const ANCHOR_CONFIDENCE: f32 = 0.60;
/// Four located cards and the page title separate this page from any other.
const MIN_CARDS: usize = 4;
/// A finished sport shows this word for its level and no gain above the card.
pub(super) const MAX_LEVEL: (&str, u8) = ("最大", 100);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct SportCard {
    pub color: Option<UafSportColor>,
    pub level: Option<u8>,
    pub gain: Option<u8>,
}

fn level(text: &str) -> Option<u8> {
    // The stat icon beside the label can be read as an extra letter or hide the L.
    let (prefix, digits) = text.trim().rsplit_once(['v', 'V'])?;
    if prefix.chars().count() > 3 || prefix.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let digits = digits.trim_start_matches('.').trim();
    if digits == MAX_LEVEL.0 {
        return Some(MAX_LEVEL.1);
    }
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())?
        .filter(|lv| (1..=100).contains(lv))
}

fn anchor(column: StageRect, boxes: &[OcrTextBox]) -> Option<&OcrTextBox> {
    let mut hits = boxes.iter().filter(|b| {
        b.centered_in(column) && b.confident_text(ANCHOR_CONFIDENCE).and_then(level).is_some()
    });
    let hit = hits.next()?;
    hits.next().is_none().then_some(hit)
}

/// The colour of a card's title bar at the height of `bar`.
fn title_color(
    frame: &Frame, mapper: &ViewportMapper, layout: &UafRoiLayout, slot: usize, bar: AnchoredRegion,
) -> Option<UafSportColor> {
    let read = |region: AnchoredRegion| classify_crop(&region.crop(frame, mapper)?, &layout.color_classifier);
    read(bar).or_else(|| {
        // The golden word of a finished sport covers that place. The side of
        // the icon stays clear.
        let left = layout.training.tile_columns[slot]?.corners[0];
        let [_, top, _, bottom] = bar.corners;
        read(AnchoredRegion { corners: [left + 0.010, top, left + 0.070, bottom], ..bar })
    })
}

/// `selected` picks the title bar height. Idle and linked cards share the lower one.
/// `read_line` reads one line of text the page reader has left out.
#[allow(clippy::too_many_arguments)]
pub(super) fn sport_card(
    frame: &Frame, mapper: &ViewportMapper, layout: &UafRoiLayout, slot: usize, selected: bool,
    boxes: &[OcrTextBox], confidence: f32, read_line: &dyn Fn(StageRect) -> Option<OcrTextBox>,
) -> Option<SportCard> {
    let training = &layout.training;
    let column = training.tile_columns[slot]?.pixels(mapper)?;
    let bars = if selected { &training.selected_bars } else { &training.idle_bars };
    let color = bars[slot].and_then(|bar| title_color(frame, mapper, layout, slot, bar));
    let label = anchor(column, boxes);
    // The level gain bubble sits directly on top of the card.
    let above = |b: &OcrTextBox| {
        let r = b.rect_px;
        let y = r.y + r.height / 2;
        (column.x..column.x + column.width).contains(&(r.x + r.width / 2))
            && (column.y.saturating_sub(column.height / 5)..column.y + column.height * 3 / 5).contains(&y)
            && label.is_none_or(|l| y < l.rect_px.y + l.rect_px.height / 2)
    };
    let mut gains = boxes.iter().filter(|b| above(b)).filter_map(|b| bubble_gain(frame, b, confidence));
    // One wrong digit is another level. The word for a finished sport has no such neighbour,
    // so the match itself is enough.
    let level = label.filter(|l| l.confidence >= confidence || l.text.ends_with(MAX_LEVEL.0))
        .and_then(|l| level(&l.text));
    let first = gains.next().or_else(|| {
        if level == Some(MAX_LEVEL.1) {
            return Some(0);
        }
        // Text detection can miss a badge that lies over the trainee's clothes.
        let line = read_line(line_of(find_bubble(frame, column, label?.rect_px)?))?;
        gain(line.confident_text(confidence)?)
    });
    Some(SportCard {
        color,
        level,
        gain: if gains.next().is_some() { None } else { first },
    })
}

/// Linked cards rise by 0.7 of a label height and the selected one by 1.7.
/// Only a clear lead over the next highest card names the selection.
fn selected(anchors: &[(usize, StageRect)]) -> Option<usize> {
    let mut order: Vec<_> = anchors.iter().map(|(i, r)| (r.y + r.height / 2, *i, r.height)).collect();
    order.sort_unstable();
    let [(top, slot, height), (next, ..), ..] = order[..] else { return None };
    ((next - top) * 10 >= height * 8).then_some(slot)
}

/// Only the selected card reaches this height, and the banner at the top repeats
/// its colour. Clothes behind the cards can match too, so two hits prove nothing.
pub(super) fn selected_by_color(frame: &Frame, mapper: &ViewportMapper, layout: &UafRoiLayout) -> Option<usize> {
    let banner = classify_crop(&layout.training.banner_region?.crop(frame, mapper)?, &layout.color_classifier)?;
    let title = |bars: &[Option<AnchoredRegion>; 5], slot: usize| {
        bars[slot].and_then(|bar| title_color(frame, mapper, layout, slot, bar))
    };
    let hits: Vec<usize> = (0..5)
        .filter(|&slot| title(&layout.training.selected_bars, slot) == Some(banner))
        .collect();
    let only = |slots: &[usize]| if let &[slot] = slots { Some(slot) } else { None };
    // Below the raised title is the pale picture. A title there belongs to an idle card.
    only(&hits).or_else(|| {
        let raised: Vec<usize> = hits.into_iter()
            .filter(|&slot| title(&layout.training.idle_bars, slot).is_none())
            .collect();
        only(&raised)
    })
}

pub fn uaf_selected_training(frame: &Frame, mapper: &ViewportMapper, layout: &UafRoiLayout) -> Option<usize> {
    selected_by_color(frame, mapper, layout)
}

/// The blue failure bubble flies to the selected card last. Other failure
/// rates may have another colour, so a missing bubble proves nothing.
pub fn uaf_preview_landed(frame: &Frame, mapper: &ViewportMapper, layout: &UafRoiLayout, slot: usize) -> bool {
    const BUBBLE: HsvRange = HsvRange { hue_deg: [196.0, 226.0], saturation: [0.74, 1.0], value: [0.74, 1.0] };
    let Some(column) = layout.training.tile_columns.get(slot).copied().flatten() else { return false };
    let [left, _, right, _] = column.corners;
    let strip = AnchoredRegion { corners: [left, 0.716, right, 0.742], zone: column.zone };
    strip.crop(frame, mapper).is_some_and(|crop| {
        let (mut hits, mut total) = (0, 0);
        for rgb in samples(&crop) {
            hits += usize::from(BUBBLE.contains(hsv(rgb)));
            total += 1;
        }
        hits * 10 >= total * 6
    })
}

impl UafRoiLayout {
    /// Portraits stack from the top. Below the last bond bar the trainee and
    /// background still move. The hint and friendship effects move at the rim.
    pub fn portrait_cores(&self, frame: &Frame, mapper: &ViewportMapper) -> Vec<AnchoredRegion> {
        let slots = &self.training.partners;
        if slots.is_empty() {
            return vec![AnchoredRegion { corners: [0.83, 0.14, 0.96, 0.43], zone: uma_core::AnchorZone::Scale }];
        }
        let count = slots.iter().rposition(|p| p.bond_bar.as_ref()
            .is_some_and(|b| b.observe(frame, mapper).is_some())).map_or(0, |i| i + 1);
        slots[..count].iter().map(|slot| {
            let [x, y, r, b] = slot.portrait.corners;
            let (dx, dy) = ((r - x) / 4.0, (b - y) / 4.0);
            AnchoredRegion { corners: [x + dx, y + dy, r - dx, b - dy], ..slot.portrait }
        }).collect()
    }
}

/// The preview of `slot` has arrived. The trainee behind the numbers never
/// stops moving, so only the portraits and the banner are compared.
pub fn uaf_preview_still(
    previous: &Frame, frame: &Frame, mapper: &ViewportMapper, layout: &UafRoiLayout, slot: usize,
) -> bool {
    if (previous.width, previous.height, previous.format) != (frame.width, frame.height, frame.format)
        || ![previous, frame].into_iter().all(|f| uaf_preview_landed(f, mapper, layout, slot))
    {
        return false;
    }
    let cores = layout.portrait_cores(frame, mapper);
    let banner = AnchoredRegion { corners: [0.02, 0.168, 0.44, 0.208], zone: uma_core::AnchorZone::Scale };
    cores.len() == layout.portrait_cores(previous, mapper).len()
        && cores.into_iter().chain([banner]).all(|region| {
            region.pixels(mapper).and_then(|rect| crate::rect_mean_diff(previous, frame, rect))
                .is_some_and(|diff| diff <= 2.0)
        })
}

pub fn uaf_training_tap(mapper: &ViewportMapper, layout: &UafRoiLayout, slot: usize) -> Option<(u32, u32)> {
    let column = layout.training.tile_columns.get(slot)?.as_ref()?.pixels(mapper)?;
    // This height lies on the picture of an idle, linked or selected card.
    Some((column.x + column.width / 2, column.y + column.height * 9 / 8))
}

/// The banner names the sport, and every sport has its own training.
fn named_training(mapper: &ViewportMapper, names: &UafSportsNamesLexicon, boxes: &[OcrTextBox]) -> Option<usize> {
    let banner = AnchoredRegion { corners: [0.08, 0.175, 0.44, 0.225], zone: uma_core::AnchorZone::Scale }.pixels(mapper)?;
    let texts: Vec<_> = boxes.iter().filter(|b| b.centered_in(banner)).filter_map(|b| b.confident_text(0.9)).collect();
    [&names.blue, &names.red, &names.yellow].into_iter()
        .find_map(|sports| sports.iter().position(|name| !name.is_empty() && texts.iter().any(|t| t.contains(name.as_str()))))
}

/// The five cards as list rows. The cards never change columns, so a card whose
/// text is unreadable keeps its fixed place.
pub fn uaf_training_rows(
    frame: &Frame, mapper: &ViewportMapper, layout: &UafRoiLayout, names: Option<&UafSportsNamesLexicon>, boxes: &[OcrTextBox],
) -> Option<Vec<crate::ScannedRow>> {
    let mut anchors = Vec::with_capacity(5);
    let mut columns = Vec::with_capacity(5);
    for (i, column) in layout.training.tile_columns.iter().enumerate() {
        let column = (*column)?.pixels(mapper)?;
        anchors.extend(anchor(column, boxes).map(|b| (i, b.rect_px)));
        columns.push(column);
    }
    let by_color = selected_by_color(frame, mapper, layout);
    if by_color.is_none() && anchors.len() < MIN_CARDS {
        return None;
    }
    let selected = by_color
        .or_else(|| (anchors.len() == columns.len()).then(|| selected(&anchors)).flatten())
        // The numbers change before the next card rises, and the banner changes with them.
        .filter(|&slot| names.and_then(|names| named_training(mapper, names, boxes)).is_none_or(|named| named == slot));
    columns.into_iter().enumerate().map(|(row_index, column)| {
        Some(crate::ScannedRow {
            row_index,
            bounds_px: column,
            text: None,
            badges: Vec::new(),
            is_selected: selected.map(|slot| slot == row_index),
            tap_center: uaf_training_tap(mapper, layout, row_index)?,
        })
    }).collect()
}

pub(super) fn is_training_page(
    mapper: &ViewportMapper, layout: &UafTrainingLayout, title: &[String], boxes: &[OcrTextBox], confidence: f32,
) -> bool {
    header(mapper, layout.header_region, title, boxes, confidence)
        && layout.tile_columns.iter().flatten()
            .filter(|c| c.pixels(mapper).is_some_and(|c| anchor(c, boxes).is_some()))
            .count() >= MIN_CARDS
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_core::PixelFormat;

    fn layout() -> UafRoiLayout {
        UafRoiLayout::from_json_str(include_str!("../../../resources/vision_refs/uaf_roi_layout.json")).unwrap()
    }

    fn text(text: &str, x: u32, y: u32, confidence: f32) -> OcrTextBox {
        OcrTextBox { text: text.into(), confidence, rect_px: StageRect { x, y, width: 60, height: 22 } }
    }

    /// `lift` is how far the card rises above an idle one.
    fn read(rgb: [u8; 3], lift: u32, boxes: &[OcrTextBox]) -> Option<SportCard> {
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        let mut bytes = vec![230u8; 720 * 1280 * 4];
        for y in 1019 - lift..1047 - lift {
            for x in 49..160usize {
                let p = (y as usize * 720 + x) * 4;
                bytes[p..p + 3].copy_from_slice(&rgb);
            }
        }
        let frame = Frame {
            frame_id: 1, width: 720, height: 1280, captured_at_ms: 0,
            format: PixelFormat::Rgba8, bytes: bytes.into(),
        };
        sport_card(&frame, &mapper, &layout(), 0, lift == 38, boxes, 0.9, &|_| None)
    }

    #[test]
    fn a_card_reads_the_same_idle_linked_and_selected() {
        for lift in [0, 15, 38] {
            for (rgb, color) in [
                ([60, 150, 250], UafSportColor::Blue), ([250, 90, 80], UafSportColor::Red),
                ([255, 190, 20], UafSportColor::Yellow),
            ] {
                let boxes = [text("+6", 60, 998 - lift, 0.98), text("Lv 1", 52, 1023 - lift, 0.95)];
                let want = SportCard { color: Some(color), level: Some(1), gain: Some(6) };
                assert_eq!(read(rgb, lift, &boxes), Some(want), "{lift}");
                let unlabelled = read(rgb, lift, &boxes[..1]).unwrap();
                assert_eq!((unlabelled.color, unlabelled.gain), (Some(color), Some(6)), "{lift}");
            }
        }
    }

    #[test]
    fn a_missed_badge_is_read_once_more_from_its_own_place() {
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        let mut bytes = [233u8, 166, 91, 255].repeat(720 * 1280);
        for (xs, ys, rgb) in [(46..102, 994..1023, [255; 3]), (48..100, 996..1021, [255, 109, 35])] {
            for y in ys { for x in xs.clone() { bytes[(y * 720 + x) * 4..][..3].copy_from_slice(&rgb); } }
        }
        let frame = Frame {
            frame_id: 1, width: 720, height: 1280, captured_at_ms: 0,
            format: PixelFormat::Rgba8, bytes: bytes.into(),
        };
        let gain = |boxes: &[OcrTextBox], line: &str, confidence: f32| {
            let read = |rect_px| Some(OcrTextBox { text: line.into(), confidence, rect_px });
            sport_card(&frame, &mapper, &layout(), 0, false, boxes, 0.9, &read).unwrap().gain
        };
        let label = text("Lv73", 52, 1023, 0.98);
        assert_eq!(gain(std::slice::from_ref(&label), "+7", 0.99), Some(7));
        assert_eq!(gain(std::slice::from_ref(&label), "+7", 0.80), None);
        assert_eq!(gain(std::slice::from_ref(&label), "7", 0.99), None);
        assert_eq!(gain(&[text("Lv最大", 52, 1023, 0.98)], "+7", 0.99), Some(0));
        // Read on the device at 0.893, below what a number needs.
        assert_eq!(gain(&[text("LV最大", 52, 1023, 0.893)], "+7", 0.99), Some(0));
        // Text the page reader found stays the only witness.
        assert_eq!(gain(&[text("+6", 60, 998, 0.98), label.clone()], "+7", 0.99), Some(6));
    }

    #[test]
    fn a_finished_sport_has_the_highest_level_and_gains_nothing() {
        let boxes = [text("LV最大", 52, 983, 0.95)];
        let want = SportCard { color: Some(UafSportColor::Red), level: Some(100), gain: Some(0) };
        assert_eq!(read([250, 90, 80], 38, &boxes), Some(want));
        assert_eq!(read([250, 90, 80], 38, &[text("Lv99", 52, 983, 0.95)]).unwrap().gain, None);
        // The golden word hides the title behind it.
        let (layout, mapper) = (layout(), ViewportMapper::from_size(720, 1280).unwrap());
        let mut bytes = vec![230u8; 720 * 1280 * 4];
        let mut fill = |xs: std::ops::Range<usize>, ys: std::ops::Range<usize>, rgb: [u8; 3]| for y in ys {
            for x in xs.clone() { bytes[(y * 720 + x) * 4..][..3].copy_from_slice(&rgb); }
        };
        fill(100..410, 232..278, [250, 90, 80]);
        fill(49..160, 980..1010, [250, 90, 80]);
        fill(108..136, 980..1010, [200, 160, 90]);
        let frame = Frame {
            frame_id: 1, width: 720, height: 1280, captured_at_ms: 0,
            format: PixelFormat::Rgba8, bytes: bytes.into(),
        };
        assert_eq!(uaf_selected_training(&frame, &mapper, &layout), Some(0));
    }

    #[test]
    fn only_a_clearly_raised_card_is_the_selection() {
        let at = |lifts: [u32; 5]| -> Vec<(usize, StageRect)> {
            lifts.iter().enumerate()
                .map(|(i, lift)| (i, StageRect { x: 0, y: 1023 - lift, width: 60, height: 22 })).collect()
        };
        assert_eq!(selected(&at([38, 0, 0, 0, 15])), Some(0));
        assert_eq!(selected(&at([15, 15, 38, 15, 15])), Some(2));
        assert_eq!(selected(&at([15, 0, 0, 0, 0])), None);
        assert_eq!(selected(&at([0; 5])), None);
        assert_eq!(selected(&at([38, 0, 38, 0, 0])), None);
    }

    #[test]
    fn an_icon_read_into_the_label_does_not_hide_the_card() {
        for ok in ["Lv 1", "v1", "LLv1", "LV.1"] {
            assert_eq!(level(ok), Some(1), "{ok}");
        }
        for bad in ["1", "Lv", "3v1", "Lv0", "abcdv1"] {
            assert_eq!(level(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_selected_card_is_found_by_colour_at_its_fixed_place() {
        let layout = layout();
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        let page = |bars: &[usize], rgb: [u8; 3]| {
            let mut bytes = vec![230u8; 720 * 1280 * 4];
            let mut fill = |xs: std::ops::Range<usize>, ys: std::ops::Range<usize>| for y in ys {
                for x in xs.clone() { bytes[(y * 720 + x) * 4..][..3].copy_from_slice(&rgb); }
            };
            fill(100..410, 232..278);
            for slot in bars { let x = 49 + slot * 1275 / 10; fill(x..x + 110, 980..1010); }
            let frame = Frame {
                frame_id: 1, width: 720, height: 1280, captured_at_ms: 0,
                format: PixelFormat::Rgba8, bytes: bytes.into(),
            };
            // One label is unreadable. It must not hide its card or the selection.
            let boxes: Vec<_> = (0..5).filter(|&i| i != 2).map(|i| text("Lv 1", 52 + i * 1275 / 10, 1023, 0.95)).collect();
            uaf_training_rows(&frame, &mapper, &layout, Some(&names()), &boxes).unwrap()
        };
        let red = [250, 90, 80];
        let rows = page(&[2], red);
        assert_eq!(rows.iter().position(|r| r.is_selected == Some(true)), Some(2));
        assert!(rows[2].tap_center.0.abs_diff(359) < 6 && (1050..1090).contains(&rows[2].tap_center.1));
        assert!(page(&[2, 3], red).iter().all(|r| r.is_selected.is_none()));
        assert!(page(&[], red).iter().all(|r| r.is_selected.is_none()));
    }

    fn names() -> UafSportsNamesLexicon {
        serde_json::from_str::<crate::UafLexicon>(include_str!("../../../resources/vision_refs/uaf_cn_lexicon.json")).unwrap().sports_names
    }

    /// 25 Dec: the numbers of 动感链球 were shown while the card of 悬垂攀岩 was still raised.
    #[test]
    fn the_banner_names_the_training_the_numbers_belong_to() {
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        let named = |banner: &str, y: u32, confidence| named_training(&mapper, &names(), &[text(banner, 100, y, confidence)]);
        assert_eq!(named("动感链球", 238, 0.99), Some(2));
        assert_eq!(named("无限颠球", 238, 0.99), Some(3));
        assert_eq!(named("球类项目", 238, 0.99), None);
        assert_eq!(named("动感链球", 238, 0.5), None);
        assert_eq!(named("动感链球", 600, 0.99), None);
    }

    #[test]
    fn a_preview_has_arrived_once_the_bubble_rests_over_its_card() {
        let layout = layout();
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        let page = |bubble: usize, portrait: u8, trainee: u8| {
            let mut bytes = vec![230u8; 720 * 1280 * 4];
            let mut fill = |xs: std::ops::Range<usize>, ys: std::ops::Range<usize>, rgb: [u8; 3]| for y in ys {
                for x in xs.clone() { bytes[(y * 720 + x) * 4..][..3].copy_from_slice(&rgb); }
            };
            fill(bubble..bubble + 110, 912..956, [0, 145, 240]);
            fill(604..684, 200..280, [portrait; 3]);
            fill(200..520, 400..900, [trainee; 3]);
            Frame {
                frame_id: 1, width: 720, height: 1280, captured_at_ms: 0,
                format: PixelFormat::Rgba8, bytes: bytes.into(),
            }
        };
        let still = |a: &Frame, b: &Frame| uaf_preview_still(a, b, &mapper, &layout, 1);
        let there = page(176, 90, 10);
        // The trainee moves all the time and does not count.
        assert!(still(&there, &page(176, 90, 250)));
        assert!(!still(&page(100, 90, 10), &there));
        assert!(!still(&there, &page(304, 90, 10)));
        assert!(!still(&page(176, 10, 10), &there));

        let mut live = layout.clone();
        let layout_json: serde_json::Value = serde_json::from_str(include_str!(
            "../../../resources/vision_refs/control_layouts.json"
        )).unwrap();
        live.training.partners = serde_json::from_value(layout_json["training"]["selected_tile"]["partners"].clone()).unwrap();
        let with_partner = |face, background| {
            let mut f = page(176, face, 10);
            let data = std::sync::Arc::make_mut(&mut f.bytes);
            for y in 278..290 {
                for x in 602..682 {
                    let rgb = if x < 642 { [35, 150, 255] } else { [120; 3] };
                    data[(y * 720 + x) * 4..][..3].copy_from_slice(&rgb);
                }
            }
            for y in 300..540 {
                data[(y * 720 + 600) * 4..(y * 720 + 690) * 4].fill(background);
            }
            f
        };
        let a = with_partner(90, 10);
        assert_eq!(live.portrait_cores(&a, &mapper).len(), 1);
        assert!(uaf_preview_still(&a, &with_partner(90, 220), &mapper, &live, 1));
        assert!(!uaf_preview_still(&a, &with_partner(220, 10), &mapper, &live, 1));
        assert!(!uaf_preview_still(&a, &there, &mapper, &live, 1));
    }

    #[test]
    fn weak_or_doubtful_text_stays_unknown() {
        let blue = [60, 150, 250];
        let weak = read(blue, 0, &[text("+6", 60, 998, 0.98), text("Lv1", 52, 1023, 0.86)]).unwrap();
        assert_eq!((weak.level, weak.gain, weak.color), (None, Some(6), Some(UafSportColor::Blue)));
        let two = [text("+6", 60, 998, 0.98), text("5", 90, 999, 0.98), text("Lv 2", 52, 1023, 0.95)];
        assert_eq!(read(blue, 0, &two).unwrap().gain, Some(6));
        let split = [text("+6", 60, 998, 0.98), text("+5", 90, 999, 0.98)];
        assert_eq!(read(blue, 0, &split).unwrap().gain, None);
        assert_eq!(read(blue, 0, &[text("Lv 1", 52, 1023, 0.95), text("Lv 2", 52, 1000, 0.95)]).unwrap().level, None);
        assert_eq!(read([200, 200, 200], 0, &[text("Lv 1", 52, 1023, 0.95)]).unwrap().color, None);
    }
}
