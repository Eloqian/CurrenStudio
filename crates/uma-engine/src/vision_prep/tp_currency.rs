use crate::resource_ocr::compact_label;
use uma_vision::OcrTextBox;

pub(crate) fn payment_dialog(frame: &uma_core::Frame, mapper: &uma_core::ViewportMapper,
    boxes: &[OcrTextBox]) -> bool {
    let area = mapper.stage;
    let centered_title = boxes.iter().any(|b| {
        let x = b.rect_px.x + b.rect_px.width / 2;
        let y = b.rect_px.y + b.rect_px.height / 2;
        (area.x + area.width / 3..=area.x + area.width * 2 / 3).contains(&x)
            && (area.y + area.height / 8..area.y + area.height / 2).contains(&y)
            && matches!(b.confident_text(0.90), Some("购买宝石" | "购买胡萝卜" | "充值" | "支付订单"
                | "付费确认" | "宝石不足" | "胡萝卜不足" | "余额不足"))
    });
    centered_title && boxes.iter().any(|b| {
        b.rect_px.y > area.y + area.height / 2
            && matches!(b.confident_text(0.90), Some("确定" | "确认" | "购买" | "前往购买" | "充值" | "支付"))
            && uma_vision::is_green_button(frame, b.rect_px)
    })
}

/// A text that asks for jewels, carrots or money, and whether it was read clearly.
pub(crate) fn recovery_warning(boxes: &[OcrTextBox]) -> Option<bool> {
    let asks = |b: &&OcrTextBox| {
        let text = compact_label(&b.text);
        ["宝石不足", "萝卜不足", "宝石数量不足", "萝卜数量不足", "宝石不够", "萝卜不够", "余额不足",
            "购买宝石", "购买萝卜", "购买胡萝卜", "付费购买", "充值", "前往支付", "支付订单", "付费确认"]
            .iter().any(|label| text.contains(label))
    };
    boxes.iter().filter(asks).map(|b| b.confident_text(0.85).is_some()).max()
}
