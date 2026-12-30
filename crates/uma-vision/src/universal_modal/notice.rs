//! Pages outside a career that name maintenance, updates or data without being a server state.
use super::helpers::{ITEMS, contains};
use super::{box_center_i32, is_green_button, is_white_button, unique_label};
use crate::{AnchoredRegion, OcrTextBox};
use uma_core::{AnchorZone, Frame, ViewportMapper};

pub const NEWS_TAG: u16 = 22;
pub const DOWNLOAD_TAG: u16 = 16;
pub const PASS_NOTICE_TAG: u16 = 40;

const PAYMENT: &[&str] = &["支付", "付费", "购买", "花费", "扣除", "扣减", "售价", "价格", "兑换", "充值"];

fn compact(text: &str) -> String {
    text.split_whitespace().collect::<String>().to_ascii_uppercase()
}

/// The news list and a single article fill the screen under a 公告 title. Their
/// text is free, so nothing in it counts. Green bars also head the paragraphs
/// of an article, so only a green button beside the exit makes it a question.
pub(crate) fn news_page(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<(i32, i32)> {
    let title = AnchoredRegion { corners: [0.30, 0.02, 0.70, 0.10], zone: AnchorZone::Top }.pixels(mapper)?;
    unique_label(boxes, 0.85, |b, t| {
        b.centered_in(title) && matches!(t, "公告" | "游戏公告" | "重要公告" | "更新公告")
    })?;
    let h = frame.height;
    let exit = unique_label(boxes, 0.90, |b, t| {
        let cy = b.rect_px.y + b.rect_px.height / 2;
        (h * 80 / 100..=h * 97 / 100).contains(&cy)
            && matches!(compact(t).as_str(), "关闭" | "返回")
            && is_white_button(frame, b.rect_px)
    })?.rect_px;
    let row = exit.y.saturating_sub(exit.height)..exit.y + exit.height * 2;
    let other_owner = boxes.iter().any(|b| {
        row.contains(&(b.rect_px.y + b.rect_px.height / 2))
            && b.confident_text(0.85).is_some_and(|t| !t.is_empty())
            && is_green_button(frame, b.rect_px)
            || matches!(b.confident_text(0.80), Some("开始养成" | "当前技能点数" | "重新获得因子" | "确定因子"))
    });
    (!other_owner).then(|| box_center_i32(exit))
}

/// Places that belong to a flow of their own, which decides about the way there itself.
const OWN_WAYS: &[&str] = &["赛事", "比赛", "养成", "主页", "首页", "移籍", "演出"];

/// The white exit must be next to the green offer on the same row.
fn offer_exit(frame: &Frame, boxes: &[OcrTextBox], shop: &OcrTextBox, name: &str) -> Option<(i32, i32)> {
    let shop = shop.rect_px;
    let close = unique_label(boxes, 0.90, |b, t| {
        let r = b.rect_px;
        t == name && r.x + r.width < shop.x && (r.y + r.height / 2).abs_diff(shop.y + shop.height / 2) <= shop.height / 2
            && is_white_button(frame, r)
    })?.rect_px;
    (close.y >= frame.height / 2).then(|| box_center_i32(close))
}

/// Training pass and exchange notices can mention a reset or an exchange.
pub(super) fn offer_notice(frame: &Frame, boxes: &[OcrTextBox]) -> Option<(i32, i32)> {
    let shop = unique_label(boxes, 0.90, |b, t| {
        t.strip_prefix("前往").is_some_and(|place| !place.is_empty() && !contains(place, OWN_WAYS))
            && is_green_button(frame, b.rect_px)
    })?;
    offer_exit(frame, boxes, shop, "关闭")
}

/// On the two renewal notices the illustration can repeat the title. Read the
/// green heading and the centred offer below it, then cancel on the left.
pub(super) fn renewal_notice(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<(i32, i32)> {
    let heading = AnchoredRegion { corners: [0.30, 0.25, 0.70, 0.40], zone: AnchorZone::Scale }.pixels(mapper)?;
    let title = unique_label(boxes, 0.90, |b, _| b.centered_in(heading))?;
    let buy = match title.text.trim() {
        "优俊月享" => "购买",
        "每日能量礼包" => "购买礼包",
        _ => return None,
    };
    if !is_green_button(frame, title.rect_px) { return None; }
    let body = AnchoredRegion { corners: [0.30, 0.45, 0.70, 0.60], zone: AnchorZone::Scale }.pixels(mapper)?;
    unique_label(boxes, 0.90, |b, t| t == "现可购入" && b.centered_in(body))?;
    let right = AnchoredRegion { corners: [0.50, 0.60, 0.95, 0.70], zone: AnchorZone::Scale }.pixels(mapper)?;
    let shop = unique_label(boxes, 0.90, |b, _| b.centered_in(right) && is_green_button(frame, b.rect_px))?;
    if shop.text.trim() != buy { return None; }
    offer_exit(frame, boxes, shop, "取消").filter(|&(x, _)| x < right.x as i32)
}

/// The game asks before it loads new data. The page names an amount of data and
/// no price. Whether it words this as a question or a need does not matter.
pub(crate) fn download_question(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<(i32, i32)> {
    let title = AnchoredRegion { corners: [0.20, 0.25, 0.80, 0.40], zone: AnchorZone::Scale }.pixels(mapper)?;
    let title = boxes.iter().find(|b| b.centered_in(title)
        && b.confident_text(0.85).is_some_and(|t| contains(t, &["数据下载", "追加数据", "下载游戏资料"])))?.rect_px;
    let mut actions = boxes.iter().filter(|b| {
        b.rect_px.y + b.rect_px.height / 2 >= frame.height * 55 / 100 && is_green_button(frame, b.rect_px)
    });
    let accept = actions.next().filter(|_| actions.next().is_none())?;
    // The dialog is as wide as the page. Above it the page behind may name the TP.
    let dialog = title.y..=accept.rect_px.y + accept.rect_px.height;
    if boxes.iter().any(|b| {
        let text = compact(&b.text);
        dialog.contains(&(b.rect_px.y + b.rect_px.height / 2)) && (contains(&text, ITEMS) || contains(&text, PAYMENT))
    }) {
        return None;
    }
    (accept.rect_px.x + accept.rect_px.width / 2 > frame.width / 2
        && matches!(accept.confident_text(0.90), Some("确定" | "OK" | "下载")))
        .then(|| box_center_i32(accept.rect_px))
}

/// How far the running download is, in hundredths of a percent. The number
/// stands at the right end of the line that names the download.
pub fn download_progress(boxes: &[OcrTextBox]) -> Option<u16> {
    let label = boxes.iter()
        .find(|b| b.confident_text(0.85).is_some_and(|t| contains(t, DOWNLOADING)))?.rect_px;
    let mut shown = boxes.iter().filter(|b| {
        let r = b.rect_px;
        r.x >= label.x + label.width && (r.y + r.height / 2).abs_diff(label.y + label.height / 2) <= label.height / 2
    }).filter_map(|b| hundredths(&compact(b.confident_text(0.85)?)));
    shown.next().filter(|_| shown.next().is_none())
}

pub(super) const DOWNLOADING: &[&str] = &["正在下载", "下载中"];

fn hundredths(text: &str) -> Option<u16> {
    let number = text.strip_suffix('%')?;
    let (whole, part) = number.split_once('.').unwrap_or((number, "0"));
    if part.len() > 2 || ![whole, part].iter().all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let part = part.parse::<u16>().ok()? * if part.len() == 1 { 10 } else { 1 };
    whole.parse::<u16>().ok()?.checked_mul(100)?.checked_add(part).filter(|&shown| shown <= 10_000)
}

#[cfg(test)]
#[path = "notice_tests.rs"]
mod tests;
