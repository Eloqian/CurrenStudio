//! Shared pure-function CN OCR normalization rules for skill names and event titles.

use std::borrow::Cow;

fn simplify_ocr_hint_chars(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_whitespace() {
            continue;
        }
        let mapped = match ch {
            '發' => '发',
            '開' => '开',
            '運' => '运',
            '會' => '会',
            other => other,
        };
        out.push(mapped);
    }
    out
}

/// Normalizes known CN OCR confusions for the skill `"率先发力"`.
///
/// Triggers when the text contains `"率先"` plus either `'发'` or `'力'`,
/// or contains `"发力"` plus either `'率'` or `'先'` (after whitespace removal
/// and minimal traditional-to-simplified folding).
pub fn normalize_cn_skill_ocr(raw: &str) -> Cow<'_, str> {
    let compact = simplify_ocr_hint_chars(raw);
    let matches_first = compact.contains("率先") && (compact.contains('发') || compact.contains('力'));
    let matches_second = compact.contains("发力") && (compact.contains('率') || compact.contains('先'));
    if matches_first || matches_second {
        Cow::Owned("率先发力".to_owned())
    } else {
        Cow::Borrowed(raw)
    }
}

/// Fallback CN event-title normalization for `"开运☆你也会幸福"`.
///
/// Callers should invoke this **only after** prior exact, partial, and fuzzy
/// title lookups find no closer candidate, so distinct titles are never shadowed.
pub fn normalize_cn_event_title_ocr(raw: &str) -> Cow<'_, str> {
    let compact = simplify_ocr_hint_chars(raw);
    let has_luck = compact.contains('开') || compact.contains('运');
    let has_phrase = compact.contains("你也会") || compact.contains("幸福");
    if has_luck && has_phrase {
        Cow::Owned("开运☆你也会幸福".to_owned())
    } else {
        Cow::Borrowed(raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_cn_skill_ocr_variants_without_false_positives() {
        for sample in [
            "率先发力",
            "率先发",
            "率先力",
            "率先 发X",
            "率先發力",
            "率先發",
            "率发力",
            "先发力",
            "先發力",
        ] {
            assert_eq!(normalize_cn_skill_ocr(sample), "率先发力", "{sample}");
        }
        for other in ["", "率先", "发力", "先发制人", "蓄力爆发", "全力发力", "领先一步"] {
            assert_eq!(normalize_cn_skill_ocr(other), other, "{other}");
        }
    }

    #[test]
    fn normalizes_cn_event_title_fallback_without_false_positives() {
        for sample in [
            "开运☆你也会幸福",
            "开☆你也会",
            "运★你也会",
            "开 幸福",
            "运☆幸福",
            "開運☆你也會幸福",
            "開☆幸福",
        ] {
            assert_eq!(
                normalize_cn_event_title_ocr(sample),
                "开运☆你也会幸福",
                "{sample}"
            );
        }
        for other in ["", "开运", "你也会幸福", "新春祈福", "大吉大利", "好运连连"] {
            assert_eq!(normalize_cn_event_title_ocr(other), other, "{other}");
        }
    }
}
