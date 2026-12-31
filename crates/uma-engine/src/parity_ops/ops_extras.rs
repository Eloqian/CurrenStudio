//! Operational parity helpers: alert rate limiting, per-run summary formatting,
//! single-account task queue, and deck-based stat target recommendations.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtendedAlertTopic {
    RunSummary,
    ThreeStarFactor,
    Paused,
    Error,
    DailyComplete,
    BatchComplete,
    FactorTargetReached,
    TpInsufficient,
    SuspectedTakeover,
    NoClub,
    HighDifficultyLossStreak,
    TwLoginCaptcha,
    MidRunSkillCheckPassed,
}

pub const DEFAULT_ALERT_COOLDOWN_MS: u64 = 60 * 60 * 1000;

/// Per-`(scope, topic)` rate limiter for high-noise operator alerts (e.g. takeover, no-club).
#[derive(Debug, Default, Clone)]
pub struct AlertRateLimiter {
    last_sent_ms: BTreeMap<(String, ExtendedAlertTopic), u64>,
}

impl AlertRateLimiter {
    pub fn should_send(
        &mut self,
        scope: &str,
        topic: ExtendedAlertTopic,
        now_ms: u64,
        cooldown_ms: u64,
    ) -> bool {
        let key = (scope.to_owned(), topic);
        if let Some(&prev) = self.last_sent_ms.get(&key)
            && now_ms.saturating_sub(prev) < cooldown_ms
        {
            return false;
        }
        self.last_sent_ms.insert(key, now_ms);
        true
    }
}

#[derive(Debug, Clone, Default)]
pub struct RunSummaryInput {
    pub trainee_name: Option<String>,
    pub scenario_label: String,
    pub stats: [Option<u16>; 5],
    pub eval_rank: Option<String>,
    pub skills_learned: Option<usize>,
    pub race_jewels: Option<u32>,
    pub factors_text: Option<String>,
    pub alarms_used: Option<u8>,
    pub succeeded: bool,
}

/// One fact on each line, without device or account identifiers. What was not read is left out.
pub fn format_run_summary(input: &RunSummaryInput) -> String {
    let head = [input.trainee_name.as_deref(), Some(input.scenario_label.as_str()), (!input.succeeded).then_some("未完成")];
    let mut lines = vec![head.into_iter().flatten().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ")];
    lines.extend(input.eval_rank.as_ref().map(|rank| format!("评价：{rank}")));
    if input.stats.iter().any(Option::is_some) {
        let stats: Vec<_> = ["速度", "耐力", "力量", "毅力", "智力"].iter().zip(input.stats)
            .map(|(name, value)| value.map_or_else(|| format!("{name} 未读到"), |v| format!("{name} {v}")))
            .collect();
        lines.push(format!("五维：{}", stats.join("、")));
    }
    lines.extend(input.skills_learned.map(|n| format!("技能：{n} 个")));
    lines.extend(input.race_jewels.map(|n| format!("本局比赛获得宝石（已确认）：{n} 个")));
    lines.extend(input.alarms_used.map(|n| format!("闹钟：用了 {n} 个")));
    lines.push(input.factors_text.clone().unwrap_or_else(|| "因子：没有读到，请在游戏里查看".into()));
    lines.join("\n")
}

#[derive(Debug, Clone, Copy)]
pub struct SupportCardBrief {
    /// `0..=4` = Speed/Stamina/Power/Guts/Wit, `5` = Friend, `6` = Group.
    pub card_type: u8,
    /// `1` = R, `2` = SR, `3` = SSR.
    pub rarity: u8,
    /// `0..=4` limit breaks.
    pub limit_break: u8,
}

/// Computes 100-aligned recommended training stat targets from a 6-card deck.
///
/// Scales contribution by card type, rarity, and limit break, applies a +20% boost
/// when a friend or group card is present, and returns a recommendation without
/// modifying any saved user configuration.
pub fn recommend_stat_targets_from_deck(cards: &[SupportCardBrief]) -> [u16; 5] {
    let mut raw = [600u32; 5];
    let mut has_pal = false;
    for card in cards.iter().take(6) {
        let rarity_bonus = match card.rarity {
            3 => 160u32,
            2 => 115,
            _ => 80,
        };
        let lb_bonus = u32::from(card.limit_break.min(4)) * 25;
        if let Some(slot) = raw.get_mut(usize::from(card.card_type)) {
            *slot = slot.saturating_add(rarity_bonus + lb_bonus);
        } else if matches!(card.card_type, 5 | 6) {
            has_pal = true;
        }
    }
    raw.map(|v| {
        let boosted = if has_pal { v * 120 / 100 } else { v };
        (((boosted + 50) / 100) * 100).clamp(400, 1600) as u16
    })
}
