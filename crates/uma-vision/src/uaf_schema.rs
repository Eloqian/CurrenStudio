//! Versioned JSON schemas for external U.A.F. hot-calibration assets.
//!
//! `verified_on_live_cn` defaults to `false`; missing or `null` regions fail closed to `None`.

use serde::{Deserialize, Serialize};
use uma_core::UafSportColor;

use crate::{AnchoredRegion, ButtonSpec, ColorMarker, HsvRange};

pub const UAF_ASSET_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafColorLabels {
    pub labels: Vec<String>,
    pub short: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafColorsLexicon {
    pub blue: UafColorLabels,
    pub red: UafColorLabels,
    pub yellow: UafColorLabels,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafLobbyLexicon {
    pub sport_overview_button: Vec<String>,
    pub consultation_button: Vec<String>,
    pub tournament_open_button: Vec<String>,
    pub qualifying_level_prefix: Vec<String>,
    pub remaining_consult_suffix: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafTrainingLexicon {
    pub title: Vec<String>,
    pub consultation_button: Vec<String>,
    pub level_prefix: Vec<String>,
    pub level_gain_prefix: Vec<String>,
    pub heat_active_labels: Vec<String>,
    pub heat_remaining_suffix: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafConsultLexicon {
    pub title: Vec<String>,
    pub confirm_title: Vec<String>,
    pub no_selection: Vec<String>,
    pub execute_button: Vec<String>,
    pub confirm_button: Vec<String>,
    pub cancel_button: Vec<String>,
    pub remaining_label: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafOverviewLexicon {
    pub title: Vec<String>,
    pub total_label: Vec<String>,
    pub target_level_label: Vec<String>,
    pub close_button: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafTournamentLexicon {
    pub opening_title: Vec<String>,
    pub result_title: Vec<String>,
    pub summary_title: Vec<String>,
    pub win_badge_text: Vec<String>,
    pub lose_badge_text: Vec<String>,
    pub total_win_label: Vec<String>,
    pub overall_victory_labels: Vec<String>,
    pub all_win_labels: Vec<String>,
    pub advance_button: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafConcertLexicon {
    pub title: Vec<String>,
    pub skip_button: Vec<String>,
    pub confirm_button: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafCalendarFinalsLexicon {
    pub qualifiers: Vec<String>,
    pub semifinals: Vec<String>,
    pub finals: Vec<String>,
    pub race_day: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafSportsNamesLexicon {
    pub blue: [String; 5],
    pub red: [String; 5],
    pub yellow: [String; 5],
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafLexicon {
    pub schema_version: u32,
    pub scenario: String,
    pub locale: String,
    pub verified_on_live_cn: bool,
    pub scenario_banner_titles: Vec<String>,
    pub colors: UafColorsLexicon,
    pub lobby: UafLobbyLexicon,
    pub training: UafTrainingLexicon,
    pub consultation_modal: UafConsultLexicon,
    pub sport_overview: UafOverviewLexicon,
    pub tournament: UafTournamentLexicon,
    pub concert_prompt: UafConcertLexicon,
    pub calendar_finals: UafCalendarFinalsLexicon,
    pub sports_names: UafSportsNamesLexicon,
}

impl UafLexicon {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != UAF_ASSET_SCHEMA_VERSION {
            return Err(format!("unsupported uaf lexicon schema_version {}", self.schema_version));
        }
        if self.scenario != "uaf" {
            return Err(format!("unexpected uaf lexicon scenario '{}'", self.scenario));
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let lex: Self = serde_json::from_str(raw).map_err(|e| format!("uaf lexicon json: {e}"))?;
        lex.validate()?;
        Ok(lex)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct UafColorClassifier {
    pub blue: Option<HsvRange>,
    pub red: Option<HsvRange>,
    pub yellow: Option<HsvRange>,
    pub min_coverage: f32,
    pub min_margin: f32,
}

impl Default for UafColorClassifier {
    fn default() -> Self {
        Self { blue: None, red: None, yellow: None, min_coverage: 0.12, min_margin: 0.05 }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafLobbyLayout {
    pub scenario_badge: Option<AnchoredRegion>,
    pub color_totals: [Option<AnchoredRegion>; 3],
    pub heat_markers: [Option<ColorMarker>; 3],
    pub heat_charge_counts: [Option<AnchoredRegion>; 3],
    pub consultation_button: Option<ButtonSpec>,
    pub consultation_remaining: Option<AnchoredRegion>,
    /// Summer camp joins rest and outing, so the lower row has three buttons.
    pub camp_consultation_button: Option<ButtonSpec>,
    pub camp_consultation_remaining: Option<AnchoredRegion>,
    pub sport_overview_button: Option<ButtonSpec>,
    pub friend_outing_badge: Option<ColorMarker>,
    pub tournament_open_button: Option<ButtonSpec>,
}

impl UafLobbyLayout {
    /// The count belongs to the row whose button was found.
    pub fn badge_region(&self, mapper: &uma_core::ViewportMapper, button: Option<(i32, i32)>) -> Option<AnchoredRegion> {
        let camp = button.zip(self.camp_consultation_button.as_ref().and_then(|s| s.region.pixels(mapper)))
            .is_some_and(|((x, _), r)| x == (r.x + r.width / 2) as i32);
        if camp { self.camp_consultation_remaining } else { self.consultation_remaining }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafTrainingLayout {
    /// Shared with the selected training reader when the vision bundle is attached.
    #[serde(skip)]
    pub partners: Vec<crate::PartnerSlotLayout>,
    pub header_region: Option<AnchoredRegion>,
    /// One per card, tall enough for the level label of an idle, linked or selected card.
    pub tile_columns: [Option<AnchoredRegion>; 5],
    /// Part of each title bar that only the raised, selected card reaches.
    pub selected_bars: [Option<AnchoredRegion>; 5],
    /// The same part of the title bar on idle and linked cards.
    pub idle_bars: [Option<AnchoredRegion>; 5],
    /// The name of the selected sport, on its colour.
    pub banner_region: Option<AnchoredRegion>,
    pub tile_lock_markers: [Option<ColorMarker>; 5],
    pub sidebar_color_totals: [Option<AnchoredRegion>; 3],
    pub sidebar_heat_markers: [Option<ColorMarker>; 3],
    pub sidebar_heat_charge_counts: [Option<AnchoredRegion>; 3],
    pub consultation_button: Option<ButtonSpec>,
    pub consultation_remaining: Option<AnchoredRegion>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafConsultPairButtons {
    pub blue_to_red: Option<ButtonSpec>,
    pub blue_to_yellow: Option<ButtonSpec>,
    pub red_to_blue: Option<ButtonSpec>,
    pub red_to_yellow: Option<ButtonSpec>,
    pub yellow_to_blue: Option<ButtonSpec>,
    pub yellow_to_red: Option<ButtonSpec>,
}

impl UafConsultPairButtons {
    pub fn get(&self, from: UafSportColor, to: UafSportColor) -> Option<&ButtonSpec> {
        use UafSportColor::{Blue, Red, Yellow};
        match (from, to) {
            (Blue, Red) => self.blue_to_red.as_ref(),
            (Blue, Yellow) => self.blue_to_yellow.as_ref(),
            (Red, Blue) => self.red_to_blue.as_ref(),
            (Red, Yellow) => self.red_to_yellow.as_ref(),
            (Yellow, Blue) => self.yellow_to_blue.as_ref(),
            (Yellow, Red) => self.yellow_to_red.as_ref(),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafConsultPage {
    pub header_region: Option<AnchoredRegion>,
    /// Current count. Never read the number to the right of the preview arrow here.
    pub remaining_region: Option<AnchoredRegion>,
    pub projected_remaining_region: Option<AnchoredRegion>,
    pub current_board: [Option<AnchoredRegion>; 5],
    pub after_board: [Option<AnchoredRegion>; 5],
    pub action_button: Option<ButtonSpec>,
    pub cancel_button: Option<ButtonSpec>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafConsultModalLayout {
    pub selection: UafConsultPage,
    pub confirmation: UafConsultPage,
    pub no_selection_region: Option<AnchoredRegion>,
    pub remaining_before_selection: Option<AnchoredRegion>,
    pub pair_buttons: UafConsultPairButtons,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafSportOverviewLayout {
    pub header_region: Option<AnchoredRegion>,
    pub target_level_region: Option<AnchoredRegion>,
    pub color_totals: [Option<AnchoredRegion>; 3],
    pub sport_level_cells: [[Option<AnchoredRegion>; 5]; 3],
    pub close_button: Option<ButtonSpec>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafTournamentResultLayout {
    pub header_region: Option<AnchoredRegion>,
    pub total_wins_region: Option<AnchoredRegion>,
    pub result_list: Option<AnchoredRegion>,
    pub advance_button: Option<ButtonSpec>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafTournamentOpenLayout {
    pub header_region: Option<AnchoredRegion>,
    pub start_button: Option<ButtonSpec>,
    /// Touch area of the last tournament's own button, whose look is not known.
    pub final_start_area: Option<AnchoredRegion>,
    pub cutin_marker: Option<ColorMarker>,
    pub cutin_skip: Option<ButtonSpec>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafConcertLayout {
    pub header_region: Option<AnchoredRegion>,
    pub skip_button: Option<ButtonSpec>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafRoiLayout {
    pub schema_version: u32,
    pub scenario: String,
    pub verified_on_live_cn: bool,
    pub color_classifier: UafColorClassifier,
    pub lobby: UafLobbyLayout,
    pub training: UafTrainingLayout,
    pub consultation_modal: UafConsultModalLayout,
    pub sport_overview: UafSportOverviewLayout,
    pub tournament_open: UafTournamentOpenLayout,
    pub tournament_result: UafTournamentResultLayout,
    pub tournament_summary: UafTournamentResultLayout,
    pub concert_prompt: UafConcertLayout,
    pub heat_cutin_marker: Option<ColorMarker>,
}

impl UafRoiLayout {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != UAF_ASSET_SCHEMA_VERSION {
            return Err(format!("unsupported uaf layout schema_version {}", self.schema_version));
        }
        if self.scenario != "uaf" {
            return Err(format!("unexpected uaf layout scenario '{}'", self.scenario));
        }
        let cc = self.color_classifier;
        if !(cc.min_coverage > 0.0 && cc.min_coverage <= 1.0 && cc.min_margin >= 0.0 && cc.min_margin <= 1.0) {
            return Err("invalid uaf color_classifier thresholds".into());
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let lay: Self = serde_json::from_str(raw).map_err(|e| format!("uaf roi layout json: {e}"))?;
        lay.validate()?;
        Ok(lay)
    }
}
