//! Dialogs of the preparation, read from their own texts and buttons.
use crate::resource_ocr::compact_label;
use crate::scenarios::{EventDifficulty, PrepModal};
use uma_core::{AnchorZone, Frame, StageRect, ViewportMapper};
use uma_vision::universal_modal::{
    is_auto_select_legacy_modal, is_borrow_confirm_modal, is_career_mode_select,
};
use uma_vision::{AnchoredRegion, OcrTextBox, is_green_button, is_white_button};

pub(crate) fn observe(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<PrepModal> {
    let evidence = match (is_borrow_confirm_modal(boxes), is_career_mode_select(boxes), is_auto_select_legacy_modal(boxes)) {
        (false, false, false) => return None,
        (true, false, false) => parents_modal(frame, mapper, boxes, true),
        (false, false, true) => parents_modal(frame, mapper, boxes, false),
        (false, true, false) => accept(frame, mapper, boxes, &["确定", "确认", "决定", "OK"])
            .map(|accept| PrepModal::CareerMode { difficulty: mode_cards(frame, mapper, boxes), accept }),
        _ => None,
    };
    Some(evidence.unwrap_or(PrepModal::Unverified))
}

/// A protected dialog must supply its own enabled affirmative button.
fn accept(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    labels: &[&str],
) -> Option<(i32, i32)> {
    let area = AnchoredRegion {
        corners: [0.28, 0.50, 0.96, 0.94],
        zone: AnchorZone::Scale,
    }
    .pixels(mapper)?;
    let mut hits = boxes.iter().filter(|b| {
        b.centered_in(area)
            && b.confident_text(0.9).is_some_and(|t| labels.contains(&t))
            && is_green_button(frame, b.rect_px)
    });
    let hit = hits.next()?;
    hits.next()
        .is_none()
        .then(|| super::rect_center(hit.rect_px))
}

/// Coins are allowed. A dialog that names jewels, carrots, money or TP is never answered.
fn parents_modal(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox], borrow: bool) -> Option<PrepModal> {
    let priced = ["萝卜", "宝石", "付费", "支付", "充值", "购买", "训练值", "TP"];
    if boxes.iter().any(|b| { let text = compact_label(&b.text); priced.iter().any(|word| text.contains(word)) }) {
        return None;
    }
    let cancel = boxes.iter().find(|b| {
        b.confident_text(0.90) == Some("取消")
            && b.rect_px.x + b.rect_px.width / 2 < frame.width * 55 / 100
            && b.rect_px.y + b.rect_px.height / 2 >= frame.height * 50 / 100
            && is_white_button(frame, b.rect_px)
    })?;
    let labels: &[&str] = if borrow { &["借用", "租借", "确定", "确认", "OK"] } else { &["确定", "OK"] };
    Some(PrepModal::Parents {
        borrow, accept: accept(frame, mapper, boxes, labels)?, cancel: super::rect_center(cancel.rect_px),
    })
}

fn mode_id(label: &str) -> Option<u8> {
    match label {
        // 普通养成 is the manual tab beside 自主训练养成, not a difficulty.
        "普通模式" => Some(0),
        "活动模式" | "活动养成" | "挑战训练员技能考试" => Some(1),
        _ => {
            let level = label
                .strip_prefix("活动模式")
                .or_else(|| label.strip_prefix("活动难度"))?
                .trim_start_matches(':');
            let digits = level.strip_prefix("Lv.").unwrap_or(level);
            digits.parse::<u8>().ok()
        }
    }
}

fn mode_label(label: &str) -> (&str, bool) {
    for mark in ["已选择", "已选中", "选择中"] {
        if let Some(s) = label
            .strip_prefix(mark)
            .or_else(|| label.strip_suffix(mark))
        {
            return (s.trim_matches(':'), true);
        }
    }
    (label, false)
}

/// Picture cards mark the chosen one with a green bracket outside its corner,
/// left of and above the card's title.
fn card_selected(frame: &Frame, mapper: &ViewportMapper, title: StageRect) -> Option<bool> {
    let mut corner = AnchoredRegion {
        corners: [0.0365, 0.0, 0.0425, 0.0125],
        zone: AnchorZone::Scale,
    }
    .pixels(mapper)?;
    corner.y = title.y.checked_sub(corner.height * 35 / 16)?;
    match super::checkbox_hsv_ratios(frame, corner) {
        (green, _) if green >= 0.70 => Some(true),
        (_, blank) if blank >= 0.95 => Some(false),
        _ => None,
    }
}

/// None unless every card is read and exactly one is chosen.
fn mode_cards(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<EventDifficulty> {
    let area = AnchoredRegion {
        corners: [0.08, 0.10, 0.92, 0.80],
        zone: AnchorZone::Center,
    }
    .pixels(mapper)?;
    let cards = boxes.iter().any(|b| compact_label(&b.text) == "挑战训练员技能考试");
    let mut selected = None;
    let mut buttons = Vec::new();
    for b in boxes.iter().filter(|b| b.centered_in(area)) {
        let label = compact_label(&b.text);
        let (label, marked) = mode_label(&label);
        let Some(tier) = mode_id(label) else {
            continue;
        };
        b.confident_text(0.9)?;
        if selected == Some(tier) || buttons.iter().any(|(id, _)| *id == tier) {
            return None;
        }
        let chosen = if cards {
            card_selected(frame, mapper, b.rect_px)?
        } else {
            marked || is_green_button(frame, b.rect_px)
        };
        if chosen {
            if selected.replace(tier).is_some() {
                return None;
            }
        } else if cards || is_white_button(frame, b.rect_px) {
            buttons.push((tier, super::rect_center(b.rect_px)));
        }
    }
    Some(EventDifficulty { selected: selected?, buttons })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vision_prep::tests::{b, mk};

    const GREEN: [u8; 4] = [100, 220, 30, 255];
    const WHITE: [u8; 4] = [249, 249, 249, 255];

    fn see(rects: &[([f64; 4], [u8; 4])], boxes: &[OcrTextBox]) -> PrepModal {
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        observe(&mk(720, 1280, rects), &mapper, boxes).expect("a dialog")
    }

    /// Places of the dialog recorded on 23 December.
    #[test]
    fn exam_cards_read_the_bracketed_choice_and_other_cards_stay_unread() {
        let (w, h) = (720, 1280);
        let green = [191, 233, 35, 255];
        let accept = ([0.52, 0.895, 0.915, 0.95], GREEN);
        let bracket = |title: f64| ([0.034, title - 0.0275, 0.06, title - 0.0125], green);
        let ground = ([0.0, 0.0, 1.0, 1.0], WHITE);
        let mut boxes = [
            b("选择养成模式", [0.3694, 0.0391, 0.6333, 0.0648], w, h),
            b("普通模式", [0.2750, 0.1320, 0.4681, 0.1617], w, h),
            b("不会挑战训练员技能考试", [0.2750, 0.2117, 0.6056, 0.2320], w, h),
            b("挑战训练员技能考试", [0.2722, 0.3133, 0.6958, 0.3391], w, h),
            b("剩余8天", [0.2569, 0.7852, 0.4222, 0.8078], w, h),
            b("确定", [0.6639, 0.9094, 0.7778, 0.9398], w, h),
        ];
        for (title, selected, other) in [(0.1320, 0, 1), (0.3133, 1, 0)] {
            let PrepModal::CareerMode { difficulty: Some(shown), .. } = see(&[ground, accept, bracket(title)], &boxes) else {
                panic!("card {selected}")
            };
            assert_eq!((shown.selected, shown.buttons[0].0), (selected, other));
        }
        let unread = |rects: &[_], boxes: &[OcrTextBox]| {
            matches!(see(rects, boxes), PrepModal::CareerMode { difficulty: None, accept } if accept.1 > 1160)
        };
        assert!(unread(&[ground, accept, bracket(0.1320), bracket(0.3133)], &boxes));
        // The next event has other names. Its button is still the one of this dialog.
        (boxes[2].text, boxes[3].text) = ("不会参加纪念活动".into(), "参加纪念活动".into());
        assert!(unread(&[ground, accept, bracket(0.3133)], &boxes));
        assert!(matches!(see(&[ground, bracket(0.3133)], &boxes), PrepModal::Unverified));
    }

    /// Places of the dialog recorded on 23 December, 15:05:31.
    #[test]
    fn a_parent_dialog_gives_both_answers_unless_it_names_a_price_beyond_coins() {
        let (w, h) = (720, 1280);
        let buttons = [([0.08, 0.62, 0.48, 0.69], WHITE), ([0.52, 0.62, 0.92, 0.69], GREEN)];
        let dialog = |title: &str, line: &str| vec![
            b(title, [0.3694, 0.3102, 0.6319, 0.3383], w, h),
            b(line, [0.3153, 0.4469, 0.6736, 0.4703], w, h),
            b("借用会消耗金币", [0.4139, 0.5852, 0.6264, 0.6062], w, h),
            b("取消", [0.2250, 0.6391, 0.3361, 0.6672], w, h),
            b("确定", [0.6639, 0.6375, 0.7778, 0.6680], w, h),
        ];
        for (borrow, boxes) in [
            (false, dialog("自动选择确认", "统一选择继承优俊少女？")), (true, dialog("借用确认", "是否借用？")),
        ] {
            let modal = see(&buttons, &boxes);
            let PrepModal::Parents { borrow: read, accept, cancel } = modal else { panic!("{modal:?}") };
            assert!(read == borrow && cancel.0 < 360 && accept.0 > 360 && accept.1.abs_diff(cancel.1) <= 1);
            for price in ["消耗萝卜", "支付宝石", "充值"] {
                let mut priced = boxes.clone();
                priced.push(b(price, [0.40, 0.50, 0.60, 0.53], w, h));
                assert!(matches!(see(&buttons, &priced), PrepModal::Unverified), "{price}");
            }
        }
    }
}
