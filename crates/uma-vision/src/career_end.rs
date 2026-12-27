//! The end dialog that offers two cards instead of two buttons in one row.
use crate::ocr::single_label;
use crate::{AnchoredRegion, OcrTextBox};
use uma_core::{AnchorZone, ViewportMapper};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CareerEndCards {
    /// The left card fixes a factor, for jewels or with the pass.
    pub order: crate::FactorOrderPage,
    pub finish: (i32, i32),
    pub cancel: (i32, i32),
}

pub fn career_end_cards(mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<CareerEndCards> {
    if !crate::structural_screen::is_career_completion(mapper, boxes) {
        return None;
    }
    let label = |corners, text| {
        let rect = AnchoredRegion { corners, zone: AnchorZone::Scale }.pixels(mapper)?;
        (single_label(rect, boxes, 0.90)? == text)
            .then_some(((rect.x + rect.width / 2) as i32, (rect.y + rect.height / 2) as i32))
    };
    Some(CareerEndCards {
        order: crate::factor_order::order_card(mapper, boxes),
        finish: label([0.55, 0.59, 0.92, 0.64], "完成")?,
        cancel: label([0.32, 0.69, 0.68, 0.745], "取消")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_core::StageRect;

    /// The page as read on 2026-12-24, 720x1280.
    fn page() -> Vec<OcrTextBox> {
        [
            ("养成结束确认", 266, 314, 188, 33), ("确定要结束养成吗", 263, 419, 194, 26),
            ("17pt", 416, 483, 66, 27), ("剩余技能点数", 249, 484, 132, 26),
            ("9未使用的技能点数将作废", 221, 522, 291, 30), ("100", 290, 602, 45, 23),
            ("完成", 498, 769, 62, 35), ("指定因子后结束", 89, 770, 207, 33), ("取消", 320, 902, 80, 36),
        ].map(|(text, x, y, width, height)| OcrTextBox {
            text: text.into(), confidence: 0.96, rect_px: StageRect { x, y, width, height },
        }).into()
    }

    #[test]
    fn only_the_free_card_ends_the_career() {
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        let cards = career_end_cards(&mapper, &page()).unwrap();
        assert!((400..650).contains(&cards.finish.0) && (740..820).contains(&cards.finish.1), "{cards:?}");
        assert!((250..470).contains(&cards.cancel.0) && (890..950).contains(&cards.cancel.1), "{cards:?}");
        assert!(matches!(cards.order, crate::FactorOrderPage::Card { open: Some(_), price: crate::OrderPrice::Paid }));
        for missing in ["养成结束确认", "完成", "取消"] {
            let mut boxes = page();
            boxes.retain(|b| b.text != missing);
            assert_eq!(career_end_cards(&mapper, &boxes), None, "{missing}");
        }
        let mut swapped = page();
        swapped.iter_mut().find(|b| b.text == "完成").unwrap().text = "指定因子后结束".into();
        assert_eq!(career_end_cards(&mapper, &swapped), None);
    }
}
