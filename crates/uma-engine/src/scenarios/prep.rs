use uma_core::{ActionIntent, ConsumableKind, PrepConfig, SceneId, TpRecoveryPolicy};

use super::ListSwipe;
use super::prep_legacy_filter::{LegacyFilterModalObservation, LegacyFilterState, LegacyToggleControl};
use super::{CONFIRM_PREPARATION, navigate, spend, stop, tap, wait};
use crate::flow::Point;

/// The player buys and evolves. 继续 counts the visit as made.
pub(crate) const STOP_BEFORE_SKILLS: &str = "stop before skills";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyList {
    Own,
    Friend,
}

impl LegacyList {
    pub const fn index(self) -> usize {
        match self {
            Self::Own => 0,
            Self::Friend => 1,
        }
    }
}

/// The confirmation of one drink: its name, the points it gives and the stock are all printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrinkOffer {
    pub confirm: Point,
    pub count: u16,
    pub tp: u16,
}

#[derive(Debug)]
pub struct FriendSupport {
    pub card_id: Option<u32>,
    pub mlb: bool,
    pub is_friend: bool,
    pub already_in_deck: bool,
    pub target: Point,
    pub selected: bool,
}

#[derive(Debug)]
pub struct PrepToggle {
    pub enabled: bool,
    pub button: Point,
}

#[derive(Debug, Clone)]
pub struct EventDifficulty {
    pub selected: u8,
    pub buttons: Vec<(u8, Point)>,
}

#[derive(Debug, Default)]
pub struct PrepObservation {
    pub frame_id: u64,
    pub modal: Option<PrepModal>,
    pub run_id: Option<String>,
    pub legacy_summary: Option<LegacySummary>,
    pub legacy_tabs: [Option<Point>; 2],
    /// The list the open picker shows.
    pub legacy_list: Option<LegacyList>,
    /// The portraits of the open list, in display order.
    pub legacy_candidates: Vec<Point>,
    pub legacy_highlight: Option<usize>,
    pub legacy_decide: Option<Point>,
    /// Leaves the picker without a choice.
    pub legacy_back: Option<Point>,
    /// How often a parent can still be borrowed today.
    pub guest_allowance: Option<u8>,
    pub current_tp: Option<u16>,
    /// Points the dialog that refused a start says are missing.
    pub tp_missing: Option<u16>,
    pub observed_friend_supports: Vec<FriendSupport>,
    pub observed_borrow_card_id: Option<u32>,
    pub observed_borrow_mlb: Option<bool>,
    pub observed_borrow_is_friend: Option<bool>,
    pub borrow_duplicate: bool,
    pub observed_deck_preset: Option<u8>,
    pub friend_slot_button: Option<Point>,
    /// The sixth place shows the green plus.
    pub friend_slot_empty: bool,
    pub friend_picker_open: bool,
    pub friend_picker_refresh: Option<Point>,
    pub friend_picker_scroll: Option<ListSwipe>,
    pub friend_picker_page_sig: Option<String>,
    pub borrow_filter_button: Option<Point>,
    /// The filters that show every wanted card. None when nobody knows what they are.
    pub borrow_filter_wanted: Option<[bool; FILTERS.len()]>,
    pub borrow_filter: Option<BorrowFilterPage>,
    pub double_tp: Option<PrepToggle>,
    /// The row of the doubled event was read, however weakly.
    pub double_tp_row: bool,
    pub time_saver: Option<PrepToggle>,
    pub observed_trainee_id: Option<u32>,
    /// The part of the trainee list this frame shows.
    pub trainee_grid: Option<TraineeGrid>,
    pub scenario_arrow: Option<Point>,
    pub scenario_button: Option<Point>,
    /// Control for the configured preset, when visible.
    pub deck_preset_button: Option<Point>,
    pub confirm_button: Option<Point>,
    /// Leaves the final confirmation without a start.
    pub cancel_button: Option<Point>,
    /// The way home in the bottom bar of the deck page.
    pub home_button: Option<Point>,
    pub legacy_filter_button: Option<Point>,
    pub legacy_filter_modal: Option<LegacyFilterModalObservation>,
    pub drinks_depleted: bool,
    pub stamina_item: Option<Point>,
    /// The page asks for jewels, carrots or money. It is only ever closed.
    pub carrot_item_present: bool,
    pub drink: Option<DrinkOffer>,
}

mod borrow_filter;
mod deck;
mod legacy;
mod navigation;
mod trainee;
mod modal;
mod natural_tp;
pub use modal::PrepModal;
pub use trainee::TraineeGrid;
pub use natural_tp::WAIT_NATURAL_TP_REASON;
pub(crate) use natural_tp::{declared_wait, leaves_recovery};
pub(super) use natural_tp::NaturalTp;
pub use borrow_filter::BorrowFilterPage;
pub(crate) use borrow_filter::FILTERS;
pub(crate) use deck::ordered_borrow_targets;
pub use legacy::LegacySummary;
use navigation::Dispatch;

/// Reversible navigation and picker proof for the current run.
#[derive(Debug, Default)]
pub struct PrepDeckState {
    run_id: Option<String>,
    frame_id: u64,
    proposal: Option<(ActionIntent, Dispatch)>,
    picker: deck::Picker,
    parents: legacy::Parents,
    trainee: trainee::Search,
    /// The dialog for the career mode was answered in this run.
    mode_known: bool,
    /// Since when that dialog shows cards which cannot be read, or not the wanted one.
    mode_unread_ms: Option<u64>,
    /// The wanted name was read in this run.
    trainee_known: bool,
    /// The last page was left because this run does not know its mode or its trainee.
    going_home: bool,
    /// The last run that was seen on the home page.
    home_run: Option<String>,
}

pub struct PrepFlow;

impl PrepFlow {
    pub(super) fn handles(scene: SceneId) -> bool {
        matches!(
            scene,
            SceneId::PrepScenario
                | SceneId::PrepTrainee
                | SceneId::PrepLegacy
                | SceneId::PrepDeck
                | SceneId::PrepConfirm
                | SceneId::StaminaRecovery
        )
    }

    pub fn decide(scene: SceneId, cfg: &PrepConfig, obs: &PrepObservation, turn: u16) -> ActionIntent {
        let mut scratch = LegacyFilterState::default();
        let mut deck_state = PrepDeckState::default();
        Self::decide_with_state(scene, cfg, obs, turn, &mut scratch, &mut deck_state)
    }

    pub fn decide_with_filter(
        scene: SceneId,
        cfg: &PrepConfig,
        obs: &PrepObservation,
        turn: u16,
        filter_state: &mut LegacyFilterState,
    ) -> ActionIntent {
        let mut deck_state = PrepDeckState::default();
        Self::decide_with_state(scene, cfg, obs, turn, filter_state, &mut deck_state)
    }

    pub fn decide_with_state(
        scene: SceneId,
        cfg: &PrepConfig,
        obs: &PrepObservation,
        turn: u16,
        filter_state: &mut LegacyFilterState,
        deck_state: &mut PrepDeckState,
    ) -> ActionIntent {
        Self::decide_at(scene, cfg, obs, turn, obs.frame_id, filter_state, deck_state)
    }

    pub(super) fn decide_at(
        scene: SceneId,
        cfg: &PrepConfig,
        obs: &PrepObservation,
        turn: u16,
        frame_id: u64,
        filter_state: &mut LegacyFilterState,
        deck_state: &mut PrepDeckState,
    ) -> ActionIntent {
        deck_state.begin(scene, cfg, obs, frame_id);
        if let Some(reason) = Self::stop_reason(scene, cfg) {
            return stop(reason);
        }
        if matches!(scene, SceneId::PrepScenario | SceneId::PrepConfirm) {
            // While the event runs, a start without a look at its box could take the wrong price.
            // Without the row there is no event, and the career starts at the ordinary price.
            if obs.double_tp_row && obs.double_tp.is_none() {
                return wait("await the double TP box");
            }
            for (setting, desired, reason) in [
                (&obs.double_tp, cfg.double_tp_event, "set event TP multiplier"),
                (&obs.time_saver, cfg.time_saver_mode, "set time saver mode"),
            ] {
                if let Some(toggle) = setting
                    && toggle.enabled != desired
                {
                    return tap(toggle.button, reason);
                }
            }
        }
        match scene {
            SceneId::PrepScenario if let Some(next) = obs.scenario_button => tap(next, "select scenario"),
            SceneId::PrepScenario => navigate(obs.scenario_arrow, "move scenario carousel"),
            SceneId::PrepTrainee if cfg.preserve_current_parents_and_deck => {
                Self::preserve_confirm(obs, "continue with current trainee")
            }
            SceneId::PrepTrainee if cfg.trainee_id.is_some() && cfg.trainee_id != obs.observed_trainee_id => {
                deck_state.trainee(obs)
            }
            SceneId::PrepTrainee | SceneId::PrepConfirm => navigate(obs.confirm_button, CONFIRM_PREPARATION),
            SceneId::PrepLegacy => Self::legacy(cfg, obs, filter_state, deck_state),
            SceneId::PrepDeck if !obs.friend_picker_open && obs.borrow_filter.is_none() && deck_state.goes_home(cfg) => {
                navigate(obs.home_button, "return home before the start")
            }
            SceneId::PrepDeck => Self::deck(cfg, obs, deck_state),
            SceneId::StaminaRecovery if leaves_recovery(cfg, obs) => {
                navigate(obs.confirm_button, "leave recovery for natural TP")
            }
            SceneId::StaminaRecovery => Self::recover(obs, turn),
            _ => wait("await preparation page"),
        }
    }

    /// Everything a drink costs stands in its own dialog, so nothing has to be remembered from the list.
    fn recover(obs: &PrepObservation, turn: u16) -> ActionIntent {
        match obs.drink {
            Some(DrinkOffer { confirm, count, tp }) => spend(
                confirm, ConsumableKind::UseStaminaItem, format!("prep-tp-drink-{count}-tp{tp}-{turn}"),
            ),
            None => navigate(obs.stamina_item, "select stamina recovery item"),
        }
    }

    fn preserve_confirm(obs: &PrepObservation, reason: &str) -> ActionIntent {
        match obs.confirm_button {
            Some(button) => tap(button, reason),
            None => wait("await enabled confirmation"),
        }
    }

    pub(crate) fn stop_reason(scene: SceneId, cfg: &PrepConfig) -> Option<&'static str> {
        match scene {
            SceneId::PrepConfirm if cfg.stop_before_start => Some("stop before start"),
            SceneId::SkillPurchase | SceneId::SkillEvolution if cfg.stop_before_skills => {
                Some(STOP_BEFORE_SKILLS)
            }
            SceneId::FactorResult | SceneId::FactorConfirm if cfg.stop_before_factors => {
                Some("stop before factors")
            }
            _ => None,
        }
    }
}
