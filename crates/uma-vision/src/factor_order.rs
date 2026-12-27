//! Choosing the factor a career is sure to leave, at its end. The texts and places come from the
//! client and from the pages recorded on 2026-12-25.
use crate::official_auto::lit;
use crate::{AnchoredRegion, OcrTextBox, is_green_button, is_white_button};
use uma_core::{AnchorZone, Frame, ORDERABLE_FACTORS, StageRect, ViewportMapper};

type Point = (i32, i32);
const CONFIDENCE: f32 = 0.90;
const PASS_ACTIVE: &str = "指定因子通行证生效中";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderPrice {
    /// The pass is active, nothing is paid.
    Pass,
    /// Jewels, or a ticket.
    Paid,
    Unread,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderRow {
    /// Key in [`ORDERABLE_FACTORS`].
    pub factor: &'static str,
    pub tap: Point,
    /// None while the circle reads neither chosen nor empty.
    pub chosen: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FactorOrderPage {
    /// The left card of the dialog that ends the career.
    Card { open: Option<Point>, price: OrderPrice },
    /// The chosen factor, before the career ends with it.
    Review { chosen: Option<&'static str>, pass: bool, pick: Option<Point>, go: Option<Point>, cancel: Point },
    /// The factors to choose from.
    List { rows: Vec<OrderRow>, confirm: Option<Point>, cancel: Point },
    /// With the pass, the game asks once more before a career ends without a fixed factor.
    NotFixed { go: Option<Point>, cancel: Point },
}

fn area(mapper: &ViewportMapper, corners: [f64; 4]) -> Option<StageRect> {
    AnchoredRegion { corners, zone: AnchorZone::Scale }.pixels(mapper)
}

fn center(r: StageRect) -> Point {
    ((r.x + r.width / 2) as i32, (r.y + r.height / 2) as i32)
}

fn printed(boxes: &[OcrTextBox], text: &str) -> bool {
    boxes.iter().any(|b| b.confident_text(CONFIDENCE).is_some_and(|t| t.contains(text)))
}

fn factor(text: &str) -> Option<&'static str> {
    ORDERABLE_FACTORS.iter().find(|(_, name)| *name == text).map(|(key, _)| *key)
}

pub(crate) fn order_card(mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> FactorOrderPage {
    // The ribbon of the pass and its last day follow each other closely under the title.
    let on_card = |corners, wanted: &dyn Fn(&str) -> bool| {
        let place = area(mapper, corners)?;
        boxes.iter().find(|b| b.centered_in(place) && b.confident_text(CONFIDENCE).is_some_and(wanted))
    };
    const TITLE_AND_RIBBON: [f64; 4] = [0.04, 0.59, 0.49, 0.685];
    let price = if on_card(TITLE_AND_RIBBON, &|t| t == PASS_ACTIVE).is_some() {
        OrderPrice::Pass
    } else if on_card([0.32, 0.46, 0.49, 0.52], &|t| t.parse::<u32>().is_ok_and(|n| n > 0)).is_some() {
        OrderPrice::Paid
    } else {
        OrderPrice::Unread
    };
    let open = on_card(TITLE_AND_RIBBON, &|t| t == "指定因子后结束").map(|b| center(b.rect_px));
    FactorOrderPage::Card { open, price }
}

/// The middle of the circle in front of a factor. The list never changes its order: five blue
/// factors, then ten red ones, in two columns. What the game does not allow has a dark circle.
fn circle_place(index: usize) -> [f64; 2] {
    let (cell, top) = if index < 5 { (index, 234.0) } else { (index - 5, 538.0) };
    [[69.0, 358.0][cell % 2] / 720.0, (top + 99.0 * (cell / 2) as f64) / 1280.0]
}

/// The dialogs behind the two cards.
pub fn factor_order_dialog(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<FactorOrderPage> {
    let list = printed(boxes, "想指定的因子");
    let not_fixed = printed(boxes, "尚未指定因子") && printed(boxes, "是否直接完成养成");
    if !list && !not_fixed && !printed(boxes, "必定获得所指定的因子") {
        return None;
    }
    let stage = mapper.stage;
    let cancel = boxes.iter()
        .filter(|b| b.confident_text(CONFIDENCE) == Some("取消") && is_white_button(frame, b.rect_px))
        .map(|b| b.rect_px)
        .filter(|r| r.x + r.width / 2 < stage.x + stage.width / 2)
        .max_by_key(|r| r.y)?;
    let level = |r: StageRect| r.x > cancel.x + cancel.width
        && (r.y + r.height / 2).abs_diff(cancel.y + cancel.height / 2) <= stage.height * 15 / 1000;
    let go = boxes.iter()
        .filter(|b| matches!(b.confident_text(CONFIDENCE), Some("确定" | "确认" | "指定后结束" | "指定因子后结束" | "完成")))
        .find(|b| level(b.rect_px) && is_green_button(frame, b.rect_px))
        .map(|b| center(b.rect_px));
    if not_fixed {
        return Some(FactorOrderPage::NotFixed { go, cancel: center(cancel) });
    }
    if list {
        let rows = ORDERABLE_FACTORS.iter().enumerate().filter_map(|(i, &(key, _))| {
            let [x, y] = circle_place(i);
            let circle = area(mapper, [x - 0.022, y - 0.0125, x + 0.022, y + 0.0125])?;
            let name = area(mapper, [x + 0.05, y - 0.019, x + 0.22, y + 0.019])?;
            // Another name at this place means that this is not the page as recorded.
            let other = boxes.iter().filter(|b| b.centered_in(name))
                .filter_map(|b| factor(b.confident_text(CONFIDENCE)?)).any(|read| read != key);
            (!other).then(|| OrderRow { factor: key, tap: center(name), chosen: lit(frame, circle, 15, 80) })
        }).collect();
        return Some(FactorOrderPage::List { rows, confirm: go, cancel: center(cancel) });
    }
    let names = area(mapper, [0.09, 0.34, 0.56, 0.60])?;
    let mut chosen = boxes.iter().filter(|b| b.centered_in(names)).filter_map(|b| factor(b.confident_text(CONFIDENCE)?));
    let button = area(mapper, [0.75, 0.34, 0.96, 0.60])?;
    Some(FactorOrderPage::Review {
        chosen: chosen.next().filter(|_| chosen.next().is_none()),
        pass: printed(boxes, PASS_ACTIVE),
        pick: boxes.iter()
            .find(|b| b.centered_in(button) && matches!(b.confident_text(CONFIDENCE), Some("选择" | "更改" | "变更")))
            .map(|b| center(b.rect_px)),
        go,
        cancel: center(cancel),
    })
}

#[cfg(test)]
#[path = "factor_order_tests.rs"]
mod tests;
