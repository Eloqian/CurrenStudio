//! Values on the trainee details shown after keeping the factors.
//! The full-screen reader can join the grade (A, SS, UG…) to the number.
//! On this page even numbers over 1200 have brown strokes.
use super::*;

fn number(label: &str) -> Option<u16> {
    if !(2..=4).contains(&label.len()) || !label.bytes().all(|b| b.is_ascii_digit()) || label.starts_with('0') {
        return None;
    }
    label.parse::<u16>().ok().filter(|&n| n <= 2500)
}

/// The caller has already verified the kept trainee page (SafeDismiss 21).
/// These five boxes were measured on 720×1280 CN result pages, see VISION_CN_720.
pub fn finished_stats(frame: &Frame, mapper: &ViewportMapper, ocr: &crate::OcrEngine) -> Option<[u16; 5]> {
    let read = |left: f64| {
        let rect = AnchoredRegion {
            corners: [left / 720., 345. / 1280., (left + 69.) / 720., 374. / 1280.],
            zone: AnchorZone::Center,
        }.pixels(mapper)?;
        let hit = ocr.recognize_roi(frame, rect).ok()??;
        number(hit.confident_text(0.90)?)
    };
    Some([read(76.)?, read(210.)?, read(343.)?, read(478.)?, read(611.)?])
}

#[test]
fn the_grade_is_never_part_of_a_finished_stat() {
    for text in ["81144", "A 931", "0", "ＳＳ", "123x", "SS1182", "0991"] {
        assert_eq!(number(text), None);
    }
    assert_eq!(number("1182"), Some(1182));
    assert_eq!(number("1458"), Some(1458));
}
