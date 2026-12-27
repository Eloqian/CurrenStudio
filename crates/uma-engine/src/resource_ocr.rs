//! Quantities attached to a resource label, never a nearby account balance.
use uma_vision::OcrTextBox;

pub(crate) fn is_balance_label(text: &str) -> bool {
    let norm = text.split_whitespace().collect::<String>();
    let has_balance = ["持有", "余额", "拥有", "所持"]
        .iter()
        .any(|s| norm.contains(s))
        || (norm.contains("剩余")
            && ["萝卜", "宝石", "金币", "马尼", "玛尼"]
                .iter()
                .any(|s| norm.contains(s)));
    let has_cost = DEBITS
        .iter()
        .chain(QUOTES)
        .chain(["需要"].iter())
        .any(|s| norm.contains(s));
    has_balance && !has_cost
}

pub(crate) const DEBITS: &[&str] = &["消耗", "花费", "支付", "扣除"];
const QUOTES: &[&str] = &["报价", "售价", "单价"];

pub(crate) fn compact_label(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '０'..='９' => char::from(b'0' + (c as u32 - '０' as u32) as u8),
            '：' => ':',
            '／' => '/',
            _ => c,
        })
        .collect()
}

fn alarm_count(label: &str) -> Option<u16> {
    let value = label.trim_start_matches(':').trim_end_matches('次');
    let count = if let Some((left, total)) = value.split_once('/') {
        let count = left.parse::<u16>().ok()?;
        (count <= total.parse::<u16>().ok()?).then_some(count)?
    } else {
        value.parse().ok()?
    };
    (count > 0).then_some(count)
}

/// The clocks held before and after are read as one number: 12961295.
pub(crate) fn clocks_go_down(text: &str) -> bool {
    let digits: Vec<char> = text.chars().filter(char::is_ascii_digit).collect();
    let (before, after) = digits.split_at(digits.len().div_ceil(2));
    text.chars().all(|c| c.is_ascii_digit() || c.is_whitespace()) && digits.len() >= 2 && before != after
}

pub(crate) fn free_alarm_available<'a>(
    stock: Option<uma_core::StageRect>,
    boxes: impl IntoIterator<Item = &'a OcrTextBox>,
) -> bool {
    let mut remaining = None;
    let mut free = false;
    let mut row = 0..u32::MAX;
    for b in boxes {
        let label = compact_label(&b.text);
        let text = label.strip_prefix("今日").unwrap_or(&label);
        if [
            "用完",
            "用尽",
            "耗尽",
            "不足",
            "使用",
            "扣减",
            "已用",
            "不可用",
        ]
        .iter()
        .chain(DEBITS)
        .any(|s| text.contains(s))
            || text.strip_suffix('次').is_some_and(|s| {
                s.rsplit(|c: char| !c.is_ascii_digit()).next() == Some("0")
            })
        {
            return false;
        }
        // Ignore stock quantities, never an explicit warning in the same region.
        if stock.is_some_and(|rect| b.centered_in(rect)) {
            continue;
        }
        // Split quota labels must share the free offer's line.
        let value = if let Some((prefix, tail)) = text.split_once("免费") {
            if free
                || prefix.bytes().any(|c| c.is_ascii_digit())
                || [
                    "已", "用过", "无", "非", "招募", "抽卡", "扭蛋", "转盘", "商店",
                    "特惠", "礼包", "育成",
                ]
                .iter()
                .any(|m| prefix.contains(m))
                || !["闹钟", "重试", "续关", "免费机会"]
                    .iter()
                    .any(|m| text.contains(m))
            {
                return false;
            }
            free = true;
            let context = ["机会", "闹钟", "重试", "续关"]
                .iter()
                .find_map(|k| tail.strip_prefix(k))
                .unwrap_or(tail);
            let left = context
                .strip_prefix("剩余")
                .or_else(|| context.strip_prefix("还剩"));
            if !context.is_empty()
                && left.is_none()
                && !prefix.ends_with("剩余")
                && !prefix.ends_with("还剩")
                && !tail.starts_with("机会")
                && !tail.starts_with("闹钟")
            {
                return false;
            }
            (!context.is_empty()).then_some(left.unwrap_or(context))
        } else if let Some(rest) = text.strip_prefix("剩余").or_else(|| text.strip_prefix("还剩"))
        {
            Some(rest)
        } else if text.contains('/')
            || text
                .strip_suffix('次')
                .is_some_and(|s| s.bytes().all(|c| c.is_ascii_digit()))
        {
            Some(text)
        } else {
            continue;
        };
        if b.confident_text(0.85).is_none() {
            return false;
        }
        row.start = row.start.max(b.rect_px.y);
        row.end = row.end.min(b.rect_px.y + b.rect_px.height);
        let Some(value) = value else { continue };
        let Some(count) = alarm_count(value) else { return false };
        if remaining.replace(count).is_some_and(|old| old != count) {
            return false;
        }
    }
    free && remaining.is_some() && !row.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn label(text: &str) -> OcrTextBox {
        OcrTextBox {
            text: text.into(),
            confidence: 0.99,
            rect_px: uma_core::StageRect {
                x: 1,
                y: 1,
                width: 30,
                height: 10,
            },
        }
    }
    #[test]
    fn exhausted_or_ambiguous_free_alarm_does_not_bypass_stock_limits() {
        for s in [
            "免费机会已用完",
            "免费机会0次",
            "免费机会0/1",
            "无免费机会1次",
            "免费机会剩余0",
            "免费机会",
            "免费机会?次",
        ] {
            assert!(!free_alarm_available(None, &[label(s)]));
            assert!(!free_alarm_available(None, &[label("免费机会1次"), label(s)]));
        }
        assert!(free_alarm_available(None, &[label("免费机会剩余1次")]));
        assert!(!free_alarm_available(None, &[
            label("免费机会1次"),
            label("已耗尽")
        ]));
        for s in [
            "免费机会1次",
            "免费闹钟1次",
            "重试免费还剩1次",
            "免费续关剩余2次",
        ] {
            assert!(free_alarm_available(None, &[label(s)]), "{s}");
        }
        for s in [
            "今日已免费1次",
            "招募免费1次",
            "招募免费机会1次",
            "消耗免费闹钟1次",
            "已使用免费机会剩余1次",
            "免费剩余1次",
            "免费重试1次",
        ] {
            assert!(!free_alarm_available(None, &[label(s)]), "{s}");
        }
    }

    #[test]
    fn free_alarm_requires_consistent_remaining_evidence_across_boxes() {
        for t in [
            "剩余：0次",
            "剩余: 0",
            "还剩０次",
            "0/1",
            "0次",
            "今日０／１",
            "今日0/1",
            "剩余：2次",
            "剩余:?",
            "今日2/1",
            "0/0",
            "1/?",
            "已用尽",
        ] {
            let mut boxes = [label("免费机会1次"), label(t)];
            assert!(!free_alarm_available(None, &boxes), "{t}");
            boxes.reverse();
            assert!(!free_alarm_available(None, &boxes), "{t}");
        }
        for t in ["剩余：１次", "今日１／１", "还剩: 1", "1/2"] {
            assert!(!free_alarm_available(None, &[label(t)]));
            assert!(
                free_alarm_available(None, &[label("免费机会1次"), label(t)]),
                "{t}"
            );
            assert!(free_alarm_available(None, &[label(t), label("免费机会")]), "{t}");
        }
        assert!(free_alarm_available(None, &[label("免费机会剩余：１／２次")]));
        assert!(!free_alarm_available(None, &[label("剩余：０次免费机会1次")]));
    }

}

#[test]
fn a_lower_clock_count_is_no_free_retry() {
    assert!(!clocks_go_down("12961296") && !clocks_go_down("1296 1296") && !clocks_go_down("还剩3次"));
    assert!(clocks_go_down("12961295") && clocks_go_down("10099") && clocks_go_down("1 0"));
}
