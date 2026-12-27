//! Expose the currently observed roster for manual inspection.
use serde::Serialize;
use uma_core::{SceneId, VeteranRetainConfig};
use uma_vision::{ObservedVeteranRow, ObservedVeteranScreen, ScreenSnapshot};
use crate::EngineService;

#[derive(Debug, Clone, Default, Serialize)]
pub struct VeteranCandidatePage {
    pub frame_id: Option<u64>,
    pub items: Vec<VeteranCandidate>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VeteranCandidate {
    pub name: Option<String>,
    pub rating: Option<String>,
    pub factors: VeteranFactorSummary,
    pub reason_code: &'static str,
    pub detail: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct VeteranFactorSummary {
    pub blue_stars: Option<u8>,
    pub red_stars: Option<u8>,
    pub blue_stat: Option<u8>,
    pub red_tag: Option<String>,
}

impl EngineService {
    pub fn veteran_candidates(&self) -> VeteranCandidatePage {
        self.runtime_views.read().expect("runtime views poisoned").veteran_candidates.clone()
    }
}

impl VeteranCandidatePage {
    pub(crate) fn observe(screen: &ScreenSnapshot, observation: Option<&ObservedVeteranScreen>, retain: &VeteranRetainConfig) -> Self {
        if !screen.stable || screen.scene != SceneId::VeteranRoster {
            return Self::default();
        }
        let Some(ObservedVeteranScreen::TransferSelect { rows, .. }) = observation else {
            return Self::default();
        };
        let items = rows.iter().filter(|row| !is_protected_row(row, retain))
            .map(|row| VeteranCandidate {
                name: row.name.clone(),
                rating: row.rank_text.clone(),
                factors: VeteranFactorSummary { blue_stars: row.blue_stars, red_stars: row.red_stars,
                    blue_stat: row.blue_stat, red_tag: row.red_tag.clone() },
                reason_code: "below_retention_threshold",
                detail: "Observed row is below the configured retention thresholds.",
            }).collect();
        Self { frame_id: Some(screen.frame_id), items }
    }
}

fn is_rank_retained(rank: &str, min_rank: &str) -> bool {
    const ORDER: &[&str] = &[
        "G", "G+", "F", "F+", "E", "E+", "D", "D+", "C", "C+", "B", "B+", "A", "A+", "S", "S+",
        "SS", "SS+", "UG", "UF", "UE", "UD",
    ];
    match (
        ORDER.iter().position(|r| *r == rank),
        ORDER.iter().position(|r| *r == min_rank),
    ) {
        (Some(got), Some(min)) => got >= min,
        _ => true,
    }
}

fn is_protected_row(row: &ObservedVeteranRow, retain: &VeteranRetainConfig) -> bool {
    if (retain.protect_favorited && row.favorited) || row.locked_or_team {
        return true;
    }
    if !retain.keep_blue_stats.is_empty()
        && row.blue_stat.is_none_or(|s| s >= 5 || retain.keep_blue_stats.contains(&s))
    {
        return true;
    }
    if !retain.keep_red_tags.is_empty()
        && row.red_tag.as_deref().is_none_or(|t| t.trim().is_empty()
            || retain.keep_red_tags.iter().any(|tag| tag.trim().eq_ignore_ascii_case(t.trim())))
    {
        return true;
    }
    if let Some(min_rank) = retain.min_eval_rank.as_deref().map(str::trim).filter(|s| !s.is_empty())
        && row.rank_text.as_deref().is_none_or(|r| is_rank_retained(r, min_rank))
    {
        return true;
    }
    [(row.blue_stars, retain.min_blue_stars), (row.red_stars, retain.min_red_stars)]
        .into_iter().any(|(stars, min)| min > 0 && stars.is_none_or(|s| !(1..=3).contains(&s) || s >= min))
}


#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn veteran_factor_retention_protects_matches_and_unreadable_labels() {
        let retain = VeteranRetainConfig {
            keep_blue_stats: vec![0],
            keep_red_tags: vec!["mile".into()],
            ..Default::default()
        };
        for (blue_stat, red_tag, protected) in [
            (Some(0), Some("dirt"), true),
            (Some(1), Some("mile"), true),
            (None, Some("dirt"), true),
            (Some(1), None, true),
            (Some(1), Some("dirt"), false),
        ] {
            let row = ObservedVeteranRow {
                name: None, target: (0, 0), selected: false, favorited: false,
                locked_or_team: false, rank_text: Some("B".into()),
                blue_stars: Some(1), red_stars: Some(1), blue_stat, red_tag: red_tag.map(str::to_owned),
            };
            assert_eq!(is_protected_row(&row, &retain), protected, "{blue_stat:?} {red_tag:?}");
        }
    }

    #[test]
    fn only_confirmed_rows_below_the_policy_are_exposed() {
        let screen = ScreenSnapshot {
            frame_id: 412, scene: SceneId::VeteranRoster, confidence: 1.0, stable: true,
        };
        let row = ObservedVeteranRow {
            name: Some("Example".into()), target: (420, 300), selected: false,
            favorited: false, locked_or_team: false, rank_text: Some("B".into()),
            blue_stars: Some(1), red_stars: Some(2), blue_stat: Some(2), red_tag: Some("turf".into()),
        };
        let observation = ObservedVeteranScreen::TransferSelect {
            rows: vec![
                ObservedVeteranRow { favorited: true, ..row.clone() },
                ObservedVeteranRow { locked_or_team: true, ..row.clone() },
                ObservedVeteranRow { rank_text: Some("SS+".into()), ..row.clone() },
                ObservedVeteranRow { red_stars: None, ..row.clone() },
                ObservedVeteranRow { blue_stars: Some(3), ..row.clone() },
                row,
            ],
            global_selected_count: None, confirm_transfer: None, back_button: None, scroll_down: None,
        };
        let retain = VeteranRetainConfig { min_eval_rank: Some("A+".into()), ..Default::default() };
        let page = VeteranCandidatePage::observe(&screen, Some(&observation), &retain);
        let page = serde_json::to_value(page).unwrap();
        assert_eq!(page["frame_id"], 412);
        assert_eq!(page["items"].as_array().unwrap().len(), 1);
        assert_eq!(page["items"][0]["name"], "Example");
        assert_eq!(page["items"][0]["rating"], "B");
        assert_eq!(page["items"][0]["reason_code"], "below_retention_threshold");
        assert_eq!(page["items"][0]["factors"], json!({"blue_stars":1,"red_stars":2,"blue_stat":2,"red_tag":"turf"}));

        for (screen, obs) in [
            (ScreenSnapshot { stable: false, ..screen.clone() }, Some(&observation)),
            (ScreenSnapshot { scene: SceneId::Home, ..screen.clone() }, Some(&observation)),
            (screen, None),
        ] {
            assert_eq!(serde_json::to_value(VeteranCandidatePage::observe(&screen, obs, &retain)).unwrap(),
                json!({"frame_id":null,"items":[]}));
        }
    }
}
