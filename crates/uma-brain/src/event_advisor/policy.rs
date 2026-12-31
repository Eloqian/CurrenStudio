//! Event rules that depend on independently verified visual evidence.

use super::{CatalogEvent, EventDecision, EventQuery, GameCatalog, Rows};
use uma_core::ScenarioKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RaceResult {
    Win,
    Placing,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ObservedEvent {
    /// Complete physical layout after removing verified padding. Unknown if clipped.
    pub row_count: Option<usize>,
    /// Opt into calendar and race-result rules. EventQuery::vital must be a percentage.
    pub vitality_rules: bool,
    /// A verified result for this event prompt, never a previous race's cached finish.
    pub race_result: Option<RaceResult>,
}

impl EventDecision {
    pub(super) fn defer(reason: &str) -> Self {
        Self {
            select_index: None,
            known: false,
            matched_event_id: None,
            source: "observation_required",
            reason: reason.into(),
        }
    }

    /// A generic fallback must never substitute for a missing row or a safety decision.
    pub fn requires_observation(&self) -> bool {
        self.source == "observation_required"
    }
}

pub(super) fn resolve_rows<'a>(
    catalog: &'a GameCatalog,
    query: &EventQuery,
    evidence: Rows,
    by_id: Option<&'a CatalogEvent>,
    treatment: bool,
) -> Option<Vec<&'a CatalogEvent>> {
    let rows = &query.available_choices;
    let n = rows.len();
    // Direct catalog scoring may explicitly exclude unavailable outcomes by ID.
    // Visual callers must prove the whole sequence before applying any ordinal.
    if matches!(evidence, Rows::CatalogSubset) && n > 1 && !treatment {
        return Some(by_id.into_iter().collect());
    }
    if !(1..=5).contains(&n)
        || matches!(evidence, Rows::Observed(o) if o.row_count != Some(n))
        || !(0..n).all(|i| rows.contains(&(i as i64)))
    {
        return None;
    }
    // The follow-up can share its ID with the initial five-choice catalog entry.
    if treatment && n == 2 && matches!(evidence, Rows::Observed(_)) {
        return Some(Vec::new());
    }
    let candidates = if let Some(event) = by_id {
        if event.choices.len() == n || event.choices.len() > 5 { vec![event] } else { Vec::new() }
    } else if let Some(title) = &query.title_ocr {
        catalog.checked_event_context(title, query.scenario, query.trainee_id, query.owner, Some(n))
    } else {
        Vec::new()
    };
    if n == 1 && !matches!(evidence, Rows::Observed(_)) && candidates.is_empty() {
        return None;
    }
    Some(candidates)
}

/// When the title is missing or shared, the complete set of printed answers can
/// identify a configured event. A single familiar answer cannot. Compare against
/// unconfigured events too, so adding an override never breaks a tie by itself.
pub(super) fn configured_by_answers<'a>(
    catalog: &'a GameCatalog,
    query: &EventQuery,
    candidates: &[&'a CatalogEvent],
    config: &uma_core::EventChoiceConfig,
) -> Option<&'a CatalogEvent> {
    use crate::game_catalog::normalize_title;
    let n = query.available_choices.len();
    if n < 2 || query.choice_texts.len() != n || config.overrides.is_empty()
        || !query.available_choices.iter().copied().eq(0..n as i64)
    {
        return None;
    }
    let answers: Vec<_> = query.choice_texts.iter().map(|s| normalize_title(s)).collect();
    if answers.iter().any(String::is_empty) {
        return None;
    }
    let matches = |event: &&CatalogEvent| {
        event.choices.len() == n && event.choices.iter().zip(&answers)
            .all(|(row, answer)| row.first().is_some_and(|c| normalize_title(&c.option) == *answer))
    };
    // Most pages have no override. Only check for collisions if one actually fits.
    let event = config.overrides.keys().filter_map(|&id| catalog.event_by_id(id)).find(matches)?;
    // A missed prefix can leave every row looking exactly like another event's
    // shorter answer. Containment can only veto a match, never establish one.
    if catalog.events.values().any(|other| {
        other.id != event.id && other.choices.len() == n && other.choices.iter().zip(&answers)
            .all(|(row, answer)| row.first().is_some_and(|c| normalize_title(&c.option).contains(answer)))
    }) {
        return None;
    }
    if event.id / 10_000_000 == 50 && query.trainee_id.is_some_and(|id| id / 100 != (event.id / 1_000) % 10_000) {
        return None;
    }
    if candidates.is_empty() {
        // A readable different title, a conflicting owner or a missing row cannot
        // be repaired by matching the answers of some other event.
        if query.title_ocr.as_deref().is_some_and(|t| !catalog.find_event_candidates(t).is_empty())
            || !catalog.find_events_of(query.owner, &event.name).iter().any(|e| e.id == event.id)
        {
            return None;
        }
    } else if !candidates.iter().any(|e| e.id == event.id) {
        return None;
    }
    Some(event)
}

pub(super) fn is_acupuncturist(normalized: &str) -> bool {
    matches!(normalized, "安心泽刺刺美" | "安心针灸师登场")
}

pub(super) fn acupuncturist(
    query: &EventQuery,
    matched_event_id: Option<u32>,
    configured: Option<EventDecision>,
    stage_verified: bool,
) -> Option<EventDecision> {
    let max = query.scenario.map_or(78, ScenarioKind::max_turn);
    let turn = query.turn.filter(|t| (1..=max).contains(t));
    let index = match (query.available_choices.len(), turn) {
        (2, Some(_)) if stage_verified => 0,
        (5, Some(t)) => {
            if let Some(choice) = configured {
                return Some(choice);
            }
            if t <= 24 { 3 } else { 4 }
        }
        // The last answer declines.
        (rows @ (2 | 5), None) => rows as i64 - 1,
        _ => return None,
    };
    Some(EventDecision {
        select_index: Some(index),
        known: true,
        matched_event_id,
        source: "acupuncturist",
        reason: "Treatment choice by confirmed stage and career year, declining if undated".into(),
    })
}

impl ObservedEvent {
    /// None leaves the event to the ordinary choice, also when the vitality is not known yet.
    pub(super) fn vitality_choice(
        self,
        title: &str,
        query: &EventQuery,
        matched_event_id: Option<u32>,
    ) -> Option<EventDecision> {
        let (count, threshold, low, high) = match (title, self.race_result) {
            // Skill points are the weakest answer of both. 20 energy is worth less than 25 stat
            // points in the second year, unless so little is left that trainings fail: 30 is a rule
            // of thumb. 30 energy in the third year is worth more than 40, as long as most fits.
            ("新年的抱负", None) => (3, 30, 1, 0),
            ("新年参拜" | "新年祈福", None) => (3, 80, 0, 1),
            ("比赛胜利", Some(RaceResult::Placing)) => return None,
            ("比赛胜利", _) | (_, Some(RaceResult::Win)) => (2, 15, 1, 0),
            // The CN page prints no place, only one of these titles.
            ("赛事入围" | "比赛落败", None) | (_, Some(RaceResult::Placing)) => (2, 20, 1, 0),
            _ => return None,
        };
        let pct = query.vital.filter(|&v| v <= 100 && self.row_count == Some(count))?;
        Some(EventDecision {
            select_index: Some(if pct <= threshold { low } else { high }),
            known: true,
            matched_event_id,
            source: "vitality_rule",
            reason: format!("Vitality {pct}% compared with {threshold}%"),
        })
    }
}

fn canonical_option_key(raw: &str) -> String {
    let folded: String = raw
        .chars()
        .filter(|c| c.is_alphanumeric())
        .map(|c| match c {
            '標' => '标', '徵' => '征', '獲' => '获', '鳴' => '鸣', '認' => '认',
            '鷹' => '鹰', '見' => '见', '鑽' => '钻', '頓' => '顿', '慶' => '庆',
            '黃' => '黄', '達' => '达', '爾' => '尔', '對' => '对', '決' => '决',
            '體' => '体', '週' => '周', '榮' => '荣', '發' => '发', '書' => '书',
            '進' => '进', '宮' => '宫', '絲' => '丝', '燈' => '灯', '飛' => '飞',
            '傳' => '传', '賽' => '赛', '馬' => '马', '們' => '们', '潔' => '洁',
            '貴' => '贵', '婦' => '妇', '勝' => '胜', '調' => '调', '閃' => '闪',
            _ => c,
        })
        .collect();
    let mut s = folded.as_str();
    for prefix in ["我的目标是", "目标是", "我想要得到", "我想要获得", "想要获得", "想获得", "想得到", "用"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest;
            break;
        }
    }
    for suffix in ["的认可", "的认同", "对决"] {
        if let Some(rest) = s.strip_suffix(suffix) {
            s = rest;
            break;
        }
    }
    // The event catalog and CN character roster localize these names differently.
    match s {
        "踢踏城市" => "跳舞城",
        "曼哈顿咖啡" => "曼城茶座",
        name => name,
    }.to_owned()
}

/// Map every visible physical row of a >5-choice dynamic-subset event to a unique
/// catalog choice index using OCR labels. Fails closed if any row is unmapped or collides.
pub(super) fn match_dynamic_choices(
    event: &CatalogEvent,
    available: &[i64],
    choice_labels: &[(i64, String)],
) -> Option<Vec<(i64, usize)>> {
    let cat_keys: Vec<String> = event
        .choices
        .iter()
        .map(|outcomes| {
            outcomes
                .first()
                .map(|c| canonical_option_key(&c.option))
                .unwrap_or_default()
        })
        .collect();
    let mut out = Vec::with_capacity(available.len());
    let mut used = vec![false; event.choices.len()];
    for &ord in available {
        let label = choice_labels
            .iter()
            .find(|(idx, _)| *idx == ord)
            .map(|(_, l)| canonical_option_key(l))
            .filter(|k| !k.is_empty())?;
        let mut hits = cat_keys.iter().enumerate().filter(|(_, key)| {
            !key.is_empty() && (key.as_str() == label.as_str() || (key.chars().count() >= 2 && (label.contains(key.as_str()) || key.contains(label.as_str()))))
        });
        let (cat_idx, _) = hits.next()?;
        if hits.next().is_some() || used[cat_idx] {
            return None;
        }
        used[cat_idx] = true;
        out.push((ord, cat_idx));
    }
    Some(out)
}
