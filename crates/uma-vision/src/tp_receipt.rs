//! A recovery effect is also printed on offers. Only a completed receipt owns a dismissal.
use crate::{OcrTextBox, UniversalScreenHit, is_green_button, is_white_button};
use uma_core::Frame;

const CONFIDENCE: f32 = 0.90;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TpRecoveryItem {
    Drink(u32),
    Carrot(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TpRecoveryResult {
    pub item: Option<TpRecoveryItem>,
    pub amount: Option<u16>,
    pub dismiss: Option<(i32, i32)>,
}

impl TpRecoveryResult {
    pub(crate) fn modal(self) -> Option<UniversalScreenHit> {
        Some(UniversalScreenHit::SafeDismiss {
            tap: self.dismiss?,
            tag: 23,
        })
    }
}

pub fn tp_recovery_result(frame: &Frame, boxes: &[OcrTextBox]) -> Option<TpRecoveryResult> {
    const VETO: &[&str] = &[
        "消耗", "花费", "支付", "扣除", "扣减", "购买", "宝石", "萝卜", "金币", "马尼", "玛尼",
        "取消", "否", "确认", "道具使用", "不足", "需要", "将", "预计", "价格", "售价", "报价",
        "单价", "因子", "技能", "闹钟", "？", "?",
    ];
    if !boxes
        .iter()
        .any(|b| b.text.contains("训练值") || b.text.to_ascii_uppercase().contains("TP"))
    {
        return None;
    }
    let mut done = false;
    let mut amount = None;
    let mut dismiss = None;
    let mut white_close = false;
    let mut item = None;
    for b in boxes {
        // Weak OCR cannot prove success, but can reveal an incompatible quote or quantity.
        let text = b
            .text
            .split_whitespace()
            .collect::<String>()
            .to_ascii_uppercase();
        let t = text.as_str();
        // The CN item summary is a complete line and requires a white close below.
        if let Some(summary) = t.strip_prefix("使用") {
            let (count, name) = summary.split_once('个')?;
            let count = count.parse::<u32>().ok()?;
            if item.is_some() || count == 0 {
                return None;
            }
            b.confident_text(CONFIDENCE)?;
            item = Some(match name {
                "胡萝卜" | "萝卜" | "宝石" => TpRecoveryItem::Carrot(count),
                _ => match name.trim_end_matches(|c: char| c.is_ascii_digit()) {
                    "能量饮料" | "回复饮料" | "活力饮料" | "体力药" | "回复药" => TpRecoveryItem::Drink(count),
                    _ => return None,
                },
            });
            continue;
        }
        if VETO.iter().any(|v| t.contains(v)) || matches!(t, "回复" | "恢复" | "+" | "＋") {
            return None;
        }
        if matches!(
            t,
            "训练值已回复" | "训练值已恢复" | "TP恢复成功" | "TP已恢复" | "已恢复TP"
        ) {
            b.confident_text(CONFIDENCE)?;
            done = true;
        } else if matches!(t, "回复训练值" | "恢复训练值" | "训练值回复" | "回复TP" | "回复完毕" | "训练值")
        {
            // The last one labels the bars with the balance before and after.
            continue;
        } else if t.contains("训练值") || t.contains("TP") {
            b.confident_text(CONFIDENCE)?;
            let suffix = t.strip_prefix("回复").or_else(|| t.strip_prefix("恢复"))?;
            let digits = suffix
                .strip_suffix("训练值")
                .or_else(|| suffix.strip_suffix("TP"))?;
            let value = digits.parse::<u16>().ok()?;
            if value == 0 || amount.replace(value).is_some_and(|old| old != value) {
                return None;
            }
        } else if ["使用", "饮料", "药", "回复", "恢复"].iter().any(|s| t.contains(s)) {
            return None;
        } else if matches!(t, "关闭" | "确定" | "OK") {
            let r = b.rect_px;
            if dismiss.is_some() || r.y + r.height / 2 < frame.height * 55 / 100 {
                return None;
            }
            b.confident_text(CONFIDENCE)?;
            white_close = t == "关闭" && is_white_button(frame, r);
            if !white_close && (t == "关闭" || !is_green_button(frame, r)) {
                return None;
            }
            dismiss = Some(((r.x + r.width / 2) as i32, (r.y + r.height / 2) as i32));
        }
    }
    if (!done && amount.is_none()) || ((!done || item.is_some()) && !white_close) {
        return None;
    }
    Some(TpRecoveryResult { item, amount, dismiss })
}
