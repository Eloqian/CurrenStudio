//! TP numbers and the texts of the pages that give TP back.
use crate::resource_ocr::compact_label;
use crate::flow::Point;
use uma_core::{AnchorZone, Frame, StageRect, ViewportMapper};
use uma_vision::{AnchoredRegion, OcrTextBox, is_green_button, is_white_button};

fn parse_balance(s: &str) -> Option<u16> {
    let value = s.trim().strip_suffix("/100").unwrap_or(s.trim());
    // A signed change such as TP+100 is not the current balance.
    value
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then_some(value)?
        .parse()
        .ok()
}

/// What stands to the right of a label on its line, nearest first.
fn right_of(boxes: &[OcrTextBox], label: StageRect) -> Vec<&OcrTextBox> {
    let mut row: Vec<_> = boxes.iter().filter(|b| {
        b.rect_px.x >= label.x + label.width
            && (b.rect_px.y + b.rect_px.height / 2).abs_diff(label.y + label.height / 2) <= label.height / 2
    }).collect();
    row.sort_by_key(|b| b.rect_px.x);
    row
}

/// Numbers printed to the right of "持有数": the stock, and after an arrow what will be left of it.
fn stock_line(boxes: &[OcrTextBox], label: StageRect) -> Vec<u16> {
    right_of(boxes, label).into_iter().filter_map(|b| b.confident_text(0.85)?.trim().parse().ok()).collect()
}

/// An absent label is normal for single-dose list rows. A visible but
/// ambiguous stock label is never evidence of positive or depleted stock.
pub(super) fn drink_stock<'a>(row: impl Iterator<Item = &'a OcrTextBox>, page: &[OcrTextBox]) -> Result<Option<u16>, ()> {
    let mut stock = None;
    for b in row {
        let text = compact_label(&b.text);
        let Some(rest) = ["持有数量", "持有数", "持有", "所持", "拥有"]
            .iter()
            .find_map(|prefix| text.strip_prefix(prefix))
        else {
            continue;
        };
        b.confident_text(0.85).ok_or(())?;
        if rest.is_empty() {
            // The label is a badge. Its number stands beside it.
            super::agree(&mut stock, *stock_line(page, b.rect_px).first().ok_or(())?).ok_or(())?;
            continue;
        }
        let value = rest.trim_start_matches(':').trim_end_matches(['个', '瓶']);
        if !value.bytes().all(|c| c.is_ascii_digit()) {
            return Err(());
        }
        super::agree(&mut stock, value.parse().map_err(|_| ())?).ok_or(())?;
    }
    Ok(stock)
}

/// How many items the confirmation takes. It prints the stock before and after, not the number itself.
fn items_taken(boxes: &[OcrTextBox]) -> Option<u16> {
    let mut labels = boxes.iter().filter(|b| b.confident_text(0.85).is_some_and(|t| compact_label(t) == "持有数"));
    let label = labels.next().filter(|_| labels.next().is_none())?;
    match stock_line(boxes, label.rect_px)[..] {
        [before, after] => before.checked_sub(after).filter(|&n| n > 0),
        _ => None,
    }
}

/// The darkest pixel of a text, by its brightest channel.
fn ink(frame: &Frame, r: StageRect) -> Option<u8> {
    (r.y..r.y + r.height).flat_map(|y| (r.x..r.x + r.width).map(move |x| (y, x)))
        .map(|(y, x)| {
            let at = (y as usize * frame.width as usize + x as usize) * frame.channels();
            frame.bytes.get(at..at + 3)?.iter().copied().max()
        }).min()?
}

/// The dialog shows its buttons at once and then fades its content in. It takes no touch until
/// then. Both texts have the same brown ink, and the content is readable long before it is drawn.
pub(super) fn still_opening(frame: &Frame, boxes: &[OcrTextBox]) -> bool {
    let cancel = boxes.iter().find(|b| b.confident_text(0.90) == Some("取消")).and_then(|b| ink(frame, b.rect_px));
    let item = boxes.iter().find(|b| super::DRINKS.iter().any(|name| b.text.contains(name))).and_then(|b| ink(frame, b.rect_px));
    cancel.zip(item).is_some_and(|(cancel, item)| item > cancel.saturating_add(24))
}

/// The drinks a confirmation would take, the points they give, and the stock before them.
pub(crate) fn drink_offer(boxes: &[OcrTextBox]) -> Option<(u16, u16, u16)> {
    boxes.iter().find(|b| b.confident_text(0.90) == Some("取消"))?;
    let count = items_taken(boxes)?;
    Some((count, super::offered_points(boxes, count)?, drink_stock(boxes.iter(), boxes).ok()??))
}

fn leading_number(text: &str) -> Option<u16> {
    let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    text[..end].parse().ok()
}

/// The dialog that refuses a start.
pub(super) fn short_of_tp(boxes: &[OcrTextBox]) -> bool {
    use super::super::has_any;
    has_any(boxes, 0.85, &["训练值不足"])
        || (has_any(boxes, 0.85, &["训练值"]) && has_any(boxes, 0.85, &["还差", "还需", "不足"]))
}

pub(super) fn missing_points(boxes: &[OcrTextBox]) -> Option<u16> {
    boxes.iter().find_map(|b| {
        // The line marked ※ names the points for the doubled event cost.
        let text = compact_label(b.confident_text(0.85).filter(|t| !t.starts_with('※'))?);
        let (_, rest) = ["还需", "还差"].iter().find_map(|word| text.split_once(word))?;
        // A coloured number can be read as a box of its own.
        let amount = if rest.is_empty() {
            compact_label(right_of(boxes, b.rect_px).first()?.confident_text(0.85)?)
        } else {
            rest.to_owned()
        };
        // TP grows to 100 by itself, so no start can lack more.
        leading_number(amount.trim_start_matches(':')).filter(|n| (1..=100).contains(n))
    })
}

/// The white button that leaves a recovery page without using anything.
pub(super) fn recovery_exit(
    frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox], short: bool,
) -> Option<Point> {
    let label = |names: &'static [&'static str]| boxes.iter()
        .filter(move |b| b.confident_text(0.90).is_some_and(|t| names.contains(&t)));
    let named = label(&["取消", "返回", "关闭", "否"]).map(|b| b.rect_px)
        .find(|rect| is_white_button(frame, *rect));
    // The refusal has two buttons side by side, and a lone 否 is hard to read.
    let opposite = || {
        let green = label(&["回复", "恢复"]).map(|b| b.rect_px).find(|rect| is_green_button(frame, *rect))?;
        let x = (2 * mapper.stage.x + mapper.stage.width).checked_sub(green.x + green.width)?;
        Some(StageRect { x, ..green }).filter(|exit| exit.x + exit.width < green.x && is_white_button(frame, *exit))
    };
    named.or_else(|| short.then(opposite)?).map(super::super::rect_center)
}

/// The top bar shows the balance as "19/100". Its TP label is drawn as a logo and not read.
fn top_counter(mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<u16> {
    let bar = AnchoredRegion { corners: [0.20, 0.0, 0.80, 0.06], zone: AnchorZone::Top }.pixels(mapper)?;
    let mut counters = boxes.iter().filter(|b| b.centered_in(bar))
        .filter_map(|b| parse_balance(b.confident_text(0.85).filter(|t| t.trim().ends_with("/100"))?));
    counters.next().filter(|_| counters.next().is_none())
}

pub(crate) fn observe_tp(mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<u16> {
    let mut observed = None;
    for b in boxes {
        let Some(t) = b.confident_text(0.85) else {
            continue;
        };
        let Some(rest) = ["当前训练值", "当前TP", "训练值", "TP"]
            .iter()
            .find_map(|k| t.strip_prefix(k))
        else {
            continue;
        };
        let rest = rest.trim_start_matches([' ', ':', '：']);
        let amount = if rest.is_empty() {
            let r = b.rect_px;
            boxes
                .iter()
                .filter(|v| {
                    let other = v.rect_px;
                    other.x >= r.x + r.width
                        && other.x - (r.x + r.width) <= r.height * 4
                        && (other.y + other.height / 2).abs_diff(r.y + r.height / 2) <= r.height
                })
                .min_by_key(|v| v.rect_px.x)
                .and_then(|v| parse_balance(v.confident_text(0.85)?))
        } else {
            parse_balance(rest)
        };
        if let Some(value) = amount
            && observed.replace(value).is_some_and(|old| old != value)
        {
            return None;
        }
    }
    observed.or_else(|| top_counter(mapper, boxes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vision_prep::tests::{b, mk};

    #[test]
    fn the_refusal_names_the_missing_points_or_leaves_them_unknown() {
        let at = |text: &str, x: f64| b(text, [x, 0.47, x + 0.08, 0.49], 720, 1280);
        let missing = |boxes: &[OcrTextBox]| short_of_tp(boxes).then(|| missing_points(boxes));
        for (text, expected) in [
            ("还需4训练值才可开始养成", Some(Some(4))),
            ("训练值不足，还差：１２", Some(Some(12))),
            ("训练值不足", Some(None)),
            // More than the game ever holds by itself is a misreading.
            ("还需415训练值才可开始养成", Some(None)),
            ("还需0训练值才可开始养成", Some(None)),
            ("回复训练值", None),
        ] {
            assert_eq!(missing(&[at(text, 0.3)]), expected, "{text}");
        }
        let split = [at("训练值才可开始养成", 0.6), at("4", 0.5), at("还需", 0.4)];
        assert_eq!(missing(&split), Some(Some(4)));
        let mut pale = split.clone();
        pale[1].confidence = 0.6;
        assert_eq!(missing(&pale), Some(None));
    }

    #[test]
    fn only_a_white_button_leaves_the_recovery() {
        let (w, h) = (720, 1280);
        let mapper = ViewportMapper::from_size(w, h).unwrap();
        let (left, right) = ([0.10, 0.62, 0.45, 0.68], [0.55, 0.62, 0.90, 0.68]);
        let (green, dim) = ([100, 220, 30, 255], [90, 90, 90, 255]);
        let recover = b("回复", [0.67, 0.64, 0.78, 0.67], w, h);
        let no = b("否", [0.26, 0.64, 0.30, 0.67], w, h);
        let exit = |color, boxes: &[OcrTextBox], short| {
            recovery_exit(&mk(w, h, &[(left, color), (right, green)]), &mapper, boxes, short)
        };
        let white = [250, 250, 250, 255];
        assert!(exit(white, &[recover.clone(), no.clone()], true).is_some_and(|p| p.0 < 360));
        assert!(exit(white, std::slice::from_ref(&recover), true).is_some_and(|p| p.0 < 360));
        // Other pages show a green button too, without an exit across from it.
        assert_eq!(exit(white, std::slice::from_ref(&recover), false), None);
        for color in [green, dim] {
            assert_eq!(exit(color, &[recover.clone(), no.clone()], true), None);
        }
    }

    #[test]
    fn the_top_counter_is_read_without_its_logo() {
        let (w, h) = (720, 1280);
        let mapper = ViewportMapper::from_size(w, h).unwrap();
        let counter = b("19/100", [0.4056, 0.0266, 0.5125, 0.0461], w, h);
        let race = b("剩余0：00:005/5", [0.6139, 0.0273, 0.7972, 0.0477], w, h);
        let bond = b("80/100", [0.40, 0.40, 0.50, 0.42], w, h);
        assert_eq!(observe_tp(&mapper, &[race, counter.clone(), bond.clone()]), Some(19));
        assert_eq!(observe_tp(&mapper, &[bond]), None);
        assert_eq!(observe_tp(&mapper, &[counter.clone(), counter]), None);
    }
}
