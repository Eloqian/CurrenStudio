//! Pure-function CN OCR normalization rules exposed at the vision boundary.
//!
//! Delegates to the single source of truth in `uma_core::ocr_norm` so vision
//! scanners and catalog/brain matchers stay strictly consistent.

pub use uma_core::ocr_norm::{normalize_cn_event_title_ocr, normalize_cn_skill_ocr};

use std::borrow::Cow;

use crate::OcrTextBox;

/// Applies CN skill OCR normalization to an `OcrTextBox` label.
pub fn normalize_skill_box_text(text_box: &OcrTextBox) -> Cow<'_, str> {
    normalize_cn_skill_ocr(text_box.text.trim())
}

/// Applies fallback CN event-title OCR normalization to an `OcrTextBox` label.
///
/// Only invoke after prior exact/partial/fuzzy title lookups miss.
pub fn normalize_event_title_box_text(text_box: &OcrTextBox) -> Cow<'_, str> {
    normalize_cn_event_title_ocr(text_box.text.trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_core::StageRect;

    fn mk_box(text: &str) -> OcrTextBox {
        OcrTextBox {
            text: text.to_owned(),
            confidence: 0.95,
            rect_px: StageRect { x: 0, y: 0, width: 100, height: 24 },
        }
    }

    #[test]
    fn reexports_and_normalizes_ocr_boxes() {
        assert_eq!(normalize_skill_box_text(&mk_box(" 先发力 ")), "率先发力");
        assert_eq!(normalize_skill_box_text(&mk_box("率先发")), "率先发力");
        assert_eq!(normalize_event_title_box_text(&mk_box("运☆幸福")), "开运☆你也会幸福");
        assert_eq!(normalize_event_title_box_text(&mk_box("开你也会")), "开运☆你也会幸福");
    }
}
