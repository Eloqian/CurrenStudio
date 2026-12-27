//! Price evidence shared by factor offers and the corresponding confirmation modal.

use crate::color_probe::{hsv, samples};
use crate::{OcrTextBox, RerollCost, region::Crop};
use uma_core::{Frame, StageRect};

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct RerollPrice {
    pub carrots: Option<u32>,
    pub tp: Option<u32>,
    pub coins: Option<u32>,
    pub free: bool,
}

pub(crate) fn positive_pass_days(text: &str) -> bool {
    text.strip_prefix("还剩")
        .and_then(|v| v.strip_suffix("天截止"))
        .and_then(|v| v.parse::<u16>().ok())
        .is_some_and(|v| v > 0)
}

/// The ribbon and bubble of the event that adds free rerolls each day, on top of
/// the pass. Like the pass, they never stand in for a printed price.
pub(crate) const EVENT_RIBBON: &str = "活动中";

pub(crate) fn daily_extra(text: &str) -> bool {
    let text = text.trim_end_matches(['!', '！']);
    text.strip_prefix("每天可额外重新获得")
        .or_else(|| text.strip_prefix("每天可不消耗训练值额外重新获得"))
        .and_then(|v| v.strip_suffix('次'))
        .and_then(|v| v.parse::<u16>().ok())
        .is_some_and(|v| v > 0)
}

// Match a whole debit clause in one OCR box. A number cannot come from another
// clause, a reward, or a balance. Both "消耗30TP" and "训练值消耗0" occur.
fn debit(text: &str) -> Option<RerollPrice> {
    let text = text.strip_prefix("是否").unwrap_or(text);
    let (left, right) = ["消耗", "花费", "支付", "扣除"]
        .into_iter()
        .find_map(|verb| text.split_once(verb))?;
    let right = right.trim_start_matches([':', '：']);
    let (unit, quantity) = if left.is_empty() {
        ["TP", "金币", "萝卜"].into_iter().find_map(|unit| {
            right
                .strip_prefix(unit)
                .or_else(|| right.strip_suffix(unit))
                .map(|n| (unit, n))
        })?
    } else {
        (left, right)
    };
    let digits = quantity.trim_start_matches([':', '：', '×']);
    let digits = digits.strip_suffix('个').unwrap_or(digits);
    if !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let amount = Some(digits.parse().ok()?);
    let mut price = RerollPrice::default();
    match unit {
        "TP" => {
            price.tp = amount;
            price.free = amount == Some(0);
        }
        "金币" => price.coins = amount,
        "萝卜" => price.carrots = amount,
        _ => return None,
    }
    Some(price)
}

fn quote(text: &str) -> Option<RerollPrice> {
    fn strip_action(s: &str) -> &str {
        s.strip_suffix("重随因子")
            .or_else(|| s.strip_suffix("重随"))
            .unwrap_or(s)
    }
    // A question about using a pass is not proof that the pass is active.
    let offer = strip_action(text);
    let offer = offer.strip_prefix("本次").unwrap_or(offer);
    let active = offer
        .strip_suffix("免费")
        .unwrap_or(offer)
        .trim_end_matches(['，', ',']);
    if offer == "免费"
        || matches!(
            active,
            "通行证已生效" | "通行证生效中" | "通行证已开通" | "通行证有效" | "通行证有效期内" | "通行证可用"
        )
    {
        return Some(RerollPrice {
            free: true,
            ..Default::default()
        });
    }
    debit(strip_action(text.trim_end_matches(['?', '？'])))
}

fn compact(text: &str) -> String {
    text.split_whitespace()
        .collect::<String>()
        .to_ascii_uppercase()
        .replace("重新获得", "重随")
        .replace("再次获得", "重随")
        .replace("训练值", "TP")
        .replace("胡萝卜", "萝卜")
        .replace("宝石", "萝卜")
        .replace('🥕', "萝卜")
        .replace("马尼", "金币")
        .replace("玛尼", "金币")
}

pub(crate) fn spend_or_reroll(text: &str) -> bool {
    let line = compact(text);
    ["重随", "重新抽", "重抽", "消耗", "花费", "购买", "支付", "扣除", "需要", "付费", "使用",
        "TP", "萝卜", "金币", "通行证", "免费", "售价", "单价", "价格", "兑换", "钻石", "重置", "再次抽"]
        .iter().any(|word| line.contains(word))
}

// Only a compact symbol immediately to the left of this numeral is price evidence.
// A green background by itself is not a TP icon. Orange always vetoes TP.
fn icon_unit(frame: &Frame, number: StageRect) -> Option<&'static str> {
    let side = number.height;
    let crop = Crop::new(frame, StageRect {
        x: number.x.checked_sub(side + side / 3)?, y: number.y, width: side + side / 3, height: side,
    })?;
    let (mut orange, mut green, mut white) = (0, 0, 0);
    for rgb in samples(&crop) {
        let c = hsv(rgb);
        if c.s >= 0.55 && c.v >= 0.68 {
            orange += i32::from((12.0..=40.0).contains(&c.h_deg));
            green += i32::from((80.0..=145.0).contains(&c.h_deg));
        } else if c.s <= 0.12 && c.v > 0.87 {
            white += 1;
        }
    }
    if orange >= 70 {
        Some("萝卜")
    } else if orange == 0 && green >= 110 && white >= 60 {
        Some("TP")
    } else {
        None
    }
}

fn adjacent(a: StageRect, b: StageRect) -> bool {
    let (l, r) = if a.x <= b.x { (a, b) } else { (b, a) };
    let gap = r.x.checked_sub(l.x + l.width);
    (l.y + l.height / 2).abs_diff(r.y + r.height / 2) <= l.height.min(r.height) / 2
        && gap.is_some_and(|n| n <= l.height.max(r.height))
}

/// The price in the question before a reroll. A line that names another currency is no
/// offer to take, however the rest reads.
pub(crate) fn reroll_cost(frame: &Frame, rows: &[&OcrTextBox]) -> RerollCost {
    let price = reroll_price(Some(frame), rows.iter().copied());
    if price.as_ref().is_some_and(|p| p.carrots.or(p.coins).is_some())
        || rows.iter().any(|b| ["萝卜", "金币", "钻石"].iter().any(|unit| compact(&b.text).contains(unit)))
    {
        return RerollCost::NotTp;
    }
    match price {
        Some(price) => RerollCost::Tp(price.tp.unwrap_or(0)),
        // Lines that contradict each other: the highest price they name.
        None => rows.iter().filter_map(|b| quote(&compact(&b.text))?.tp).max().map_or(RerollCost::Unread, RerollCost::Tp),
    }
}

pub(crate) fn reroll_price<'a>(
    frame: Option<&Frame>, boxes: impl Iterator<Item = &'a OcrTextBox>,
) -> Option<RerollPrice> {
    let (mut result, mut unit, mut number) = (None, None, None);
    for b in boxes {
        let text = compact(&b.text);
        let text = text.trim_end_matches(['!', '！', '。']);
        if matches!(
            text,
            "重随" | "重随因子" | "重随确认" | "重随因子确认" | "确认" | "取消" | "确定" | "OK"
                | "今后不再提示" | "是否确认执行？" | "是否重随？" | "是否重随因子？"
                | "是否确认重随因子？" | "是否确定重随因子？" | "确定要重随因子吗？"
                | "确定要重随吗？" | "要重随因子吗？" | "是否要重随因子？"
        ) {
            continue;
        }
        if let Some(n) = text
            .strip_prefix("还可重随")
            .or_else(|| text.strip_prefix("剩余"))
            .and_then(|n| n.strip_suffix('次'))
            && n.parse::<u32>().is_ok_and(|n| n > 0)
        {
            continue;
        }
        b.confident_text(0.85)?;
        if let Some(price) = quote(text) {
            if result.as_ref().is_some_and(|prev| *prev != price) {
                return None;
            }
            result = Some(price);
        } else if matches!(text, "TP" | "萝卜" | "TP消耗" | "萝卜消耗" | "消耗TP" | "消耗萝卜")
            && unit.is_none()
        {
            unit = Some((if text.contains("TP") { "TP" } else { "萝卜" }, b.rect_px));
        } else {
            let digits = text.strip_prefix('×').unwrap_or(text);
            if number.is_some() || !digits.bytes().all(|d| d.is_ascii_digit()) {
                return None;
            }
            number = Some((digits.parse::<u32>().ok()?, b.rect_px));
        }
    }
    match (result, unit, number) {
        (price, None, None) => price,
        (None, Some((unit, r)), Some((n, digits))) if adjacent(r, digits) => {
            if unit == "TP" && frame.and_then(|f| icon_unit(f, digits)) == Some("萝卜") {
                return None;
            }
            debit(&format!("消耗{n}{unit}"))
        }
        (None, None, Some((n, digits))) => debit(&format!("消耗{n}{}", icon_unit(frame?, digits)?)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_core::StageRect;

    fn label(text: &str) -> OcrTextBox {
        OcrTextBox {
            text: text.into(),
            confidence: 0.99,
            rect_px: StageRect {
                x: 0,
                y: 0,
                width: 1,
                height: 1,
            },
        }
    }

    fn parse(lines: &[&str]) -> Option<RerollPrice> {
        let boxes: Vec<_> = lines.iter().map(|s| label(s)).collect();
        reroll_price(None, boxes.iter())
    }

    #[test]
    fn only_affirmative_entitlements_prove_free_rerolls() {
        for text in [
            "免费重随",
            "本次免费重新获得因子",
            "通行证已生效",
            "通行证有效，免费",
        ] {
            assert!(parse(&["还可重新获得3次！", "重新获得因子", text]).unwrap().free);
        }
        assert!(parse(&["通行证未生效", "需要"]).is_none());
        for veto in [
            "需要",
            "售价",
            "报价",
            "单价",
            "通行证未生效",
            "未开通",
            "未购买",
            "失效",
            "付费",
            "未",
            "不可",
            "无法",
            "过期",
            "无",
            "剩余0次",
            "通行证",
            "是否使用通行证重新获得？",
            "免费？",
            "免费机会已用完",
            "非免费",
            "消耗",
            "消耗30宝石",
            "30",
            "TP",
        ] {
            assert!(parse(&[veto]).is_none_or(|p| !p.free), "{veto}");
            assert!(parse(&["免费", veto]).is_none(), "{veto}");
        }
        let mut faint = label("通行证已生效");
        faint.confidence = 0.84;
        assert!(reroll_price(None, [&faint].into_iter()).is_none());
    }

    #[test]
    fn only_one_complete_debit_with_an_adjacent_unit_can_supply_the_price() {
        for text in [
            "是否消耗胡萝卜30个重新获得？",
            "花费30宝石",
            "支付30个萝卜",
            "萝卜扣除：30",
        ] {
            assert_eq!(parse(&[text]).unwrap().carrots, Some(30));
        }
        assert_eq!(parse(&["训练值消耗0"]).unwrap().tp, Some(0));
        assert_eq!(parse(&["是否消耗30TP？"]).unwrap().tp, Some(30));
        assert_eq!(parse(&["扣除马尼×500"]).unwrap().coins, Some(500));
        for bad in [
            "奖励30宝石",
            "获得30宝石",
            "返还30宝石",
            "持有30宝石",
            "余额30宝石",
            "剩余30宝石",
            "奖励消耗30宝石",
            "TP 0 / 金币 500",
            "免费 tp 0 / 马尼500",
            "消耗30宝石支付10宝石",
            "宝石30",
            "消耗30",
            "消耗萝卜",
            "消耗30.5TP",
            "消耗1,000金币",
            "消耗-30宝石",
        ] {
            assert!(parse(&[bad]).is_none(), "{bad}");
            assert!(parse(&["消耗30宝石", bad]).is_none(), "{bad}");
        }
        assert!(parse(&["消耗", "宝石30"]).is_none());
        assert!(parse(&["消耗30宝石", "消耗10宝石"]).is_none());
        assert!(parse(&["消耗30宝石", "消耗30TP"]).is_none());
    }
}
