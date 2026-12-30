use super::drink::{act, label, leaves};
use crate::vision_prep::drink_offer;
use uma_core::ActionIntent;

#[test]
fn a_zero_after_the_arrow_is_not_the_current_stock() {
    let mut page = vec![
        label("回复训练值", 150, 150), label("能量饮料30", 150, 240),
        label("持有数", 20, 380), label("0", 270, 380), label("1", 120, 380),
        label("取消", 80, 340), label("确定", 240, 450),
    ];
    assert_eq!(drink_offer(&page), Some((1, 30, 1)));
    assert!(matches!(act(&page), ActionIntent::ConsumableTap { .. }));
    page[4].confidence = 0.84;
    assert_eq!(drink_offer(&page), None);
    assert!(!leaves(&page) && matches!(act(&page), ActionIntent::Wait { .. }));
    // Skipping an unread cell would make the remaining two numbers look like one drink.
    page.push(label("1", 195, 380));
    assert_eq!(drink_offer(&page), None);
    assert!(matches!(act(&page), ActionIntent::Wait { .. }));
    page.pop();
    page.remove(4);
    assert!(!leaves(&page) && matches!(act(&page), ActionIntent::Wait { .. }));
    // An explicit empty stock still sends us back to wait for natural TP.
    page[2].text = "持有数量：0".into();
    assert!(leaves(&page));
}

#[test]
fn the_stock_change_must_agree_with_the_quantity_and_price() {
    let mut page = vec![
        label("使用确认", 150, 150), label("活力饮料20", 150, 240),
        label("持有数", 20, 380), label("100", 120, 380),
        label("》", 195, 380), label("99", 270, 380),
        label("取消", 80, 340), label("确定", 240, 450),
    ];
    assert_eq!(drink_offer(&page), Some((1, 20, 100)));
    assert!(matches!(act(&page), ActionIntent::ConsumableTap { .. }));
    for text in ["使用数量：2", "消耗数量：2", "×2", "消耗10宝石", "支付30", "付费", "售价30", "持有数量：99"] {
        for confidence in [0.84, 0.99] {
            let mut extra = label(text, 120, 300);
            extra.confidence = confidence;
            page.push(extra);
            assert_eq!(drink_offer(&page), None, "{text}");
            assert!(!matches!(act(&page), ActionIntent::ConsumableTap { .. }), "{text}");
            page.pop();
        }
    }
    page.remove(4);
    page[4].rect_px = page[3].rect_px;
    assert_eq!(drink_offer(&page), None);
    assert!(matches!(act(&page), ActionIntent::Wait { .. }));
}

#[test]
fn only_a_separate_arrow_can_stand_between_the_stock_counts() {
    let mut page = vec![
        label("回复训练值", 150, 150), label("能量饮料30", 150, 240),
        label("持有数", 20, 380), label("750", 120, 380),
        label("》", 195, 380), label("749", 270, 380),
        label("取消", 80, 340), label("确定", 240, 450),
    ];
    for arrow in ["》", ">", "→", "▶"] {
        page[4].text = arrow.into();
        assert_eq!(drink_offer(&page), Some((1, 30, 750)));
        assert!(matches!(act(&page), ActionIntent::ConsumableTap { .. }));
    }
    for ambiguous in ["7", "》1", "瓶", "×", ""] {
        page[4].text = ambiguous.into();
        for confidence in [0.84, 0.99] {
            page[4].confidence = confidence;
            assert_eq!(drink_offer(&page), None);
            assert!(!matches!(act(&page), ActionIntent::ConsumableTap { .. }));
        }
    }
    for x in [145, 235] {
        page[4] = label("》", x, 380);
        assert_eq!(drink_offer(&page), None, "overlapping boxes at {x}");
    }
}

#[test]
fn only_a_drink_that_is_left_or_unread_keeps_the_list_open() {
    let list = vec![
        label("回复训练值", 150, 50),
        label("胡萝卜30", 30, 120),
        label("回复30TP", 120, 120),
        label("使用", 240, 120),
        label("能量饮料30", 30, 210),
        label("持有数量：0", 120, 210),
        label("使用", 240, 210),
    ];
    assert!(leaves(&list));
    // Rows the program cannot name, whatever they are, end in the wait for natural TP and not in a stop.
    for row in [
        vec![label("活力饮科30", 30, 300), label("持有数量：2", 120, 300), label("使用", 240, 300)],
        vec![label("持有数量：2", 120, 300)],
        vec![label("使用", 240, 300)],
        vec![label("回复30TP", 120, 300)],
    ] {
        assert!(leaves(&[list.clone(), row.clone()].concat()), "{row:?}");
    }
    let named = [list.clone(), vec![label("活力饮料30", 30, 300), label("持有数量：2", 120, 300), label("使用", 240, 300)]].concat();
    assert!(matches!(act(&named), uma_core::ActionIntent::Tap { y: 310, .. }));
    let mut pale = named;
    pale[7].confidence = 0.5;
    assert!(!leaves(&pale) && matches!(act(&pale), uma_core::ActionIntent::Wait { .. }));
    // A page that shows no row yet says nothing about the stock.
    assert!(!leaves(&list[..1]));
}

/// Texts and places of the list recorded on 24 December, at half its size.
#[test]
fn items_of_an_event_do_not_hide_that_the_drinks_are_used_up() {
    let at = |text: &str, x: u32, y: u32| label(text, x / 2, y / 2);
    let list = |drinks: &str, name: &str, confidence: f32| {
        let mut boxes = vec![at("回复训练值", 280, 47)];
        for (i, (item, stock)) in [("宝石", "621"), ("能量饮料30", drinks), ("星之果实", "7"), (name, "1")].into_iter().enumerate() {
            let y = 135 + 136 * i as u32;
            boxes.extend([at(item, 150, y), at("使用", 579, y + 32), at("持有数", 174, y + 40),
                at(stock, 280, y + 40), at("训练值回复", 155, y + 74), at("30", 280, y + 74)]);
            let first = boxes.len() - 6;
            if item == name { boxes[first].confidence = confidence; }
        }
        boxes.push(at("关闭", 319, 1164));
        boxes
    };
    let chocolate = "丸善斯基的特别巧克力";
    for confidence in [0.99, 0.6] {
        assert!(leaves(&list("0", chocolate, confidence)));
        let intent = act(&list("747", chocolate, confidence));
        assert!(matches!(&intent, uma_core::ActionIntent::Tap { reason, .. } if reason == "select stamina recovery item"), "{intent:?}");
    }
}
