//! The notice that no further trained character fits.
use super::*;

pub(super) fn capacity_notice(text: &str) -> bool {
    ["殿堂优俊少女", "殿堂马娘", "殿堂"].iter().any(|name| {
        matches!(text.strip_prefix(name), Some("人数已达上限" | "人数已满" | "已达上限" | "已满"))
    })
}

/// 名人堂优俊少女已达上限 / 开始养成需要先转队名人堂优俊少女. The career cannot start,
/// and nothing here is tapped, so its buttons do not matter.
pub(super) fn hall_is_full(boxes: &[OcrTextBox]) -> bool {
    any_contains(boxes, 0.85, &["名人堂优俊少女已达上限"]) && any_contains(boxes, 0.85, &["需要先转队"])
}

pub(super) fn transfer_warning(text: &str) -> bool {
    // The complete capacity sentence is the only allowed 人数 in a redirect.
    !capacity_notice(text) && ["取消", "移籍后", "选定", "已选", "名", "位", "人数", "无法恢复",
        "本次移籍", "移籍数量", "确认移籍", "是否移籍", "移籍确认", "确定移籍",
        "无法撤回", "不可撤回", "撤销", "移籍完成后", "完成移籍后", "否", "将会", "即将"]
        .iter().any(|cue| text.contains(cue))
}

pub(super) fn full_redirect(
    frame: &Frame, boxes: &[OcrTextBox], controls: StageRect,
) -> Option<ObservedVeteranScreen> {
    // Even a weak second control makes the destination ambiguous.
    let mut redirect = None;
    for b in boxes {
        let text = b.text.trim();
        if matches!(text, "移籍" | "确定" | "确认" | "决定" | "OK") {
            return None;
        }
        if b.centered_in(controls) && matches!(text, "前往移籍" | "整理") {
            if redirect.is_some() { return None; }
            redirect = Some(b);
        }
    }
    let button = redirect?;
    button.confident_text(0.85)?;
    if !is_green_button(frame, button.rect_px) && !is_white_button(frame, button.rect_px) {
        return None;
    }
    Some(ObservedVeteranScreen::FullModal {
        transfer_button: Some(center(button.rect_px)),
        close_button: find_btn(frame, boxes, controls, &["关闭", "返回"], is_white_button),
    })
}
