//! TP balance and selected offer evidence for the recovery flow.
use super::*;
use crate::resource_ocr::{DEBITS, compact_label, is_balance_label};
use crate::scenarios::DrinkOffer;

#[path = "vision_prep/tp.rs"]
mod tp;
pub(crate) use tp::{drink_offer, observe_tp};

#[path = "vision_prep/tp_currency.rs"]
mod currency;
pub(crate) use currency::{payment_dialog, recovery_warning};

const DRINKS: &[&str] = &["能量饮料", "回复饮料", "活力饮料", "体力药", "回复药"];
const PAID: &[&str] = &["胡萝卜", "萝卜", "宝石"];

fn visible_tp(text: &str) -> Option<u16> {
    let (before, after) = text.split_once("TP")?;
    after
        .strip_prefix(['+', '＋'])
        .and_then(|n| n.parse().ok())
        .or_else(|| {
            ["回复", "恢复", "+", "＋"]
                .iter()
                .find_map(|tag| before.rsplit_once(tag)?.1.parse().ok())
        })
        .or_else(|| {
            (before.ends_with("回复") || before.ends_with("恢复"))
                .then(|| after.parse().ok())
                .flatten()
        })
}

fn agree<T: Eq>(slot: &mut Option<T>, value: T) -> Option<()> {
    if slot.as_ref().is_some_and(|old| old != &value) {
        return None;
    }
    *slot = Some(value);
    Some(())
}

/// The points the confirmation gives for this many drinks. None when it is no drink, when its texts
/// disagree, or when anything on it costs jewels, carrots or money.
fn offered_points(boxes: &[OcrTextBox], count: u16) -> Option<u16> {
    let (mut tp, mut printed, mut drink) = (None, Some(count), None);
    for b in boxes {
        let text = compact_label(&b.text).replace("训练值", "TP");
        // A price or payment warning makes this a different offer, even if
        // the item and its stock are otherwise legible.
        if ["付费", "售价", "单价", "报价", "价格", "充值", "扣减"].iter().any(|p| text.contains(p)) {
            return None;
        }
        if is_balance_label(&text) {
            continue;
        }
        let label = DRINKS.iter().find(|name| text.contains(**name));
        let currency = PAID.iter().any(|p| text.contains(p));
        let debit = DEBITS.iter().any(|p| text.contains(p)) && !text.starts_with("消耗数量");
        let quantity = ["使用数量", "使用个数", "消耗数量", "数量", "×"]
            .iter().find_map(|p| text.strip_prefix(p));
        if b.confident_text(0.85).is_none() {
            if label.is_some() || quantity.is_some() || currency || debit || visible_tp(&text).is_some() {
                return None;
            }
            continue;
        }
        if let Some(q) = visible_tp(&text) {
            agree(&mut tp, q)?;
        }
        if let Some(&name) = label {
            let (prefix, suffix) = text.split_once(name)?;
            // A dose is part of the item name. It is never the quantity.
            let n = suffix.chars().take_while(char::is_ascii_digit).count();
            let dose = if n > 0 {
                Some(suffix[..n].parse::<std::num::NonZeroU16>().ok()?)
            } else {
                None
            };
            agree(&mut drink, (name, dose))?;
            if !prefix.is_empty() {
                let used = prefix
                    .strip_prefix("使用")
                    .or_else(|| prefix.strip_prefix("消耗"))?;
                if !used.is_empty() {
                    agree(
                        &mut printed,
                        used.trim_end_matches(['个', '瓶']).parse().ok()?,
                    )?;
                }
            }
            if !suffix[n..].is_empty() {
                let q = suffix[n..].strip_prefix(['×', 'x', 'X', '*'])?;
                agree(&mut printed, q.trim_end_matches(['个', '瓶']).parse().ok()?)?;
            }
        } else if currency || debit {
            return None;
        } else if let Some(q) = quantity {
            agree(
                &mut printed,
                q.trim_start_matches([':', '：'])
                    .trim_end_matches(['个', '瓶'])
                    .parse()
                    .ok()?,
            )?;
        }
    }
    if let (_, Some(dose)) = drink? {
        agree(&mut tp, dose.get().checked_mul(count)?)?;
    }
    tp.filter(|&tp| tp > 0)
}

pub(super) fn bind_stamina(
    ctx: &mut ScenarioContext<'_>,
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) {
    match recovery_warning(boxes) {
        Some(false) => return,
        // Like a list without a usable item: closed by its white button, and the points come back by themselves.
        asks => ctx.prep.carrot_item_present = asks.is_some(),
    }
    let cfg = &ctx.config.prep;
    let short = tp::short_of_tp(boxes);
    ctx.prep.tp_missing = tp::missing_points(boxes).filter(|_| short);
    if !crate::scenarios::leaves_recovery(cfg, &ctx.prep) {
        bind_items(ctx, frame, mapper, boxes);
    }
    if crate::scenarios::leaves_recovery(cfg, &ctx.prep) {
        ctx.prep.confirm_button = tp::recovery_exit(frame, mapper, boxes, short);
    }
}

fn bind_items(
    ctx: &mut ScenarioContext<'_>,
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) {
    const TITLES: &[&str] = &["回复训练值", "训练值回复", "恢复训练值", "回复TP"];
    let StageRect {
        x, y,
        width: w,
        height: h,
        ..
    } = mapper.stage;
    let has_tp_item = has_any(boxes, 0.80, DRINKS)
        || has_any(boxes, 0.70, PAID)
        || has_any(boxes, 0.80, DEBITS)
        || has_any(boxes, 0.80, &["使用数量", "道具使用", "使用确认"]);
    if tp::short_of_tp(boxes) && !has_tp_item && has_any(boxes, 0.85, &["回复", "恢复"]) {
        if let Some(btn) = boxes
            .iter()
            .filter(|b| {
                let cx = b.rect_px.x + b.rect_px.width / 2;
                cx > x + w * 45 / 100
                    && b.confident_text(0.90)
                        .is_some_and(|t| matches!(t, "回复" | "恢复" | "是" | "确定" | "OK"))
                    && is_green_button(frame, b.rect_px)
            })
            .max_by_key(|b| b.rect_px.y)
        {
            ctx.prep.stamina_item = Some(rect_center(btn.rect_px));
        }
        return;
    }
    let shared_step3 = has_any(boxes, 0.90, &["取消"]) && has_any(boxes, 0.85, TITLES);
    if has_any(boxes, 0.85, &["道具使用", "使用确认", "使用回复"]) || shared_step3 {
        ctx.prep.carrot_item_present = has_any(boxes, 0.70, PAID);
        if ctx.prep.carrot_item_present {
            return;
        }
        let Some(stock) = tp::confirmation_stock(boxes) else { return };
        if stock.before == 0 && has_any(boxes, 0.85, DRINKS) {
            ctx.prep.drinks_depleted = true;
            return;
        }
        // Until the last tap is settled its dialog can still be on the screen.
        if ctx.awaiting_receipt || tp::still_opening(frame, boxes) {
            return;
        }
        let Some((count @ 1, points, _)) = stock.offer(boxes) else { return };
        let mut buttons = boxes.iter().filter(|b| {
            let cx = b.rect_px.x + b.rect_px.width / 2;
            let cy = b.rect_px.y + b.rect_px.height / 2;
            cx > x + w * 45 / 100 && cy > y + h / 2
                && b.confident_text(0.90).is_some_and(|t| {
                    matches!(t, "使用" | "回复" | "恢复" | "确认" | "确定" | "OK")
                })
                && is_green_button(frame, b.rect_px)
        });
        if let Some(ok) = buttons.next() && buttons.next().is_none() {
            ctx.prep.drink = Some(DrinkOffer { confirm: rect_center(ok.rect_px), count, tp: points });
        }
        return;
    }
    if has_any(boxes, 0.85, TITLES) {
        let middle = |b: &OcrTextBox| b.rect_px.y + b.rect_px.height / 2;
        let paid_y = boxes.iter().find(|b| b.confident_text(0.75)
            .is_some_and(|t| !is_balance_label(t) && PAID.iter().any(|p| t.contains(p)))).map(middle);
        let (mut drinks, mut used_up) = (0, 0);
        for row in boxes.iter().filter(|b| { let t = compact_label(&b.text); DRINKS.iter().any(|n| t.contains(n)) }) {
            drinks += 1;
            let row_y = middle(row);
            if row.confident_text(0.80).is_none_or(|t| PAID.iter().any(|p| t.contains(p)))
                || paid_y.is_some_and(|y| row_y.abs_diff(y) <= h * 4 / 100)
            {
                continue;
            }
            // The stock stands on the line below the name.
            let below = boxes.iter().filter(|b| (row_y.saturating_sub(h * 3 / 100)..=row_y + h * 5 / 100).contains(&middle(b)));
            match tp::list_stock(below, boxes) {
                Ok(Some(0)) => {
                    used_up += 1;
                    continue;
                }
                Err(()) => continue,
                _ => {}
            }
            if let Some(use_btn) = boxes.iter().filter(|b| {
                b.rect_px.x + b.rect_px.width / 2 > x + w * 60 / 100
                    && (row_y.saturating_sub(h * 2 / 100)..=row_y + h * 6 / 100).contains(&middle(b))
                    && paid_y.is_none_or(|y| middle(b) > y + h * 6 / 100)
                    && b.confident_text(0.90).is_some_and(|t| matches!(t, "使用" | "回复" | "确定"))
                    && (is_white_button(frame, b.rect_px) || is_green_button(frame, b.rect_px))
            }).min_by_key(|b| middle(b).abs_diff(row_y)) {
                ctx.prep.stamina_item = Some(rect_center(use_btn.rect_px));
                return;
            }
        }
        // What the list holds besides is no drink. A drink whose name was misread costs the wait for
        // natural TP, never an item.
        ctx.prep.drinks_depleted = drinks == used_up
            && (paid_y.is_some() || boxes.iter().any(|b| b.confident_text(0.85).is_some_and(|t| t.contains("持有"))));
    }
}
