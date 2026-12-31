use super::*;
use uma_vision::RerollCost;

#[derive(Clone, Default)]
pub struct ObservedControls {
    pub continue_button: Option<(i32, i32)>,
    pub dismiss_notice: Option<(i32, i32)>,
    pub skill_acquired_close: Option<(i32, i32)>,
    pub skill_cart_empty: bool,
    pub career_completion: Option<(i32, i32)>,
    pub factor_order: Option<uma_vision::FactorOrderPage>,
    pub training_entry: Option<(i32, i32)>,
    pub selected_training: Option<i32>,
    /// In the same order as the occupied rows of the selected training. Follow display only.
    pub partner_portraits: Vec<uma_vision::AnchoredRegion>,
    pub turn_options: Vec<TurnOption>,
    pub event_title_ocr: Option<String>,
    pub event_row_count: Option<usize>,
    pub choice_buttons: Vec<(i64, (i32, i32))>,
    pub choice_labels: Vec<(i64, String)>,
    /// One text per row of `choice_buttons`, also where it was read badly or not at all.
    pub choice_texts: Vec<String>,
    /// Whose event the page says it is, and the picture beside the title.
    pub event_owner: Option<uma_brain::EventOwner>,
    pub event_trainee: Option<u32>,
    pub restriction: Option<TrainingRestriction>,
    pub restriction_conflict: bool,
    pub trainings: [Option<RuleTraining>; 5],
    pub illness: Option<bool>,
    pub goal_race: bool,
    pub race: rules::RaceEvidence,
    pub prep_modal: Option<crate::scenarios::PrepModal>,
    pub race_turn: Option<RaceTurnContext>,
    pub hud_turn: Option<uma_vision::VisionTurnObservation>,
    pub outing: uma_vision::ObservedOutingModal,
    pub uaf: crate::UafObservation,
    pub alarm: crate::AlarmControls,
    pub alarm_button: Option<crate::flow::Point>,
    pub infirmary_button: Option<crate::flow::Point>,
    pub skill_open: Option<(i32, i32)>,
    pub skill_shop: Option<uma_vision::ObservedSkillShop>,
    pub skill_modal: Option<crate::vision_skill_shop::SkillModal>,
    pub skill_evolution: Option<uma_vision::ObservedSkillEvolution>,
    pub evolved_skill_ids: Vec<u32>,
    pub trainee_status: Option<uma_vision::aptitude_status::TraineeStatus>,
    pub trainee_conditions: Option<uma_vision::trainee_conditions::ConditionPage>,
    pub prep_legacy_blue: Option<[i32; 5]>,
    pub prep_legacy_aptitudes: Option<uma_core::ObservedFullAptitudes>,
    pub prep_confirm_aptitudes: Option<uma_core::ObservedFullAptitudes>,
    pub veteran_screen: Option<uma_vision::ObservedVeteranScreen>,
    pub factor_screen: Option<uma_vision::ObservedFactorScreen>,
    pub factor_modal: Option<uma_vision::UniversalScreenHit>,
    pub standalone: crate::StandaloneObservation,
    pub daily_choices: Option<Vec<(crate::daily_flow::DailyChoice, crate::flow::Point)>>,
    pub next_daily_page: Option<crate::ScrollGesture>,
    pub paid_race: Option<bool>,
    pub account_takeover_detected: bool,
    /// The way back to the title on the recorded login conflict, and on no other page.
    pub login_exit: Option<(i32, i32)>,
    pub daily: Option<OwnedDailyObservation>,
    pub tp_item: Option<uma_vision::TpRecoveryItem>,
    /// Drinks, their points and the stock on a confirmation that is still open.
    pub drink_offer: Option<(u16, u16, u16)>,
    pub deck_slots: Option<[uma_vision::ObservedDeckSlot; 6]>,
    pub career_menu_button: Option<(i32, i32)>,
    pub career_menu_formation: Option<(i32, i32)>,
    pub formation_summary: bool,
    pub selected_tile_detail: Option<uma_vision::ObservedTileDetail>,
    pub trainee_index: Option<Arc<uma_vision::CardSignatureIndex>>,
    pub support_index: Option<Arc<uma_vision::CardSignatureIndex>>,
    pub observed_uma_id: Option<i32>,
    pub observed_caps: Option<[u16; 5]>,
    pub observed_max_vital: Option<u16>,
    pub observed_is_qie_zhe: Option<bool>,
    pub prep_ocr_boxes: Vec<uma_vision::OcrTextBox>,
    pub race_list: Option<uma_vision::ObservedRaceList>,
    pub paddock: Option<uma_vision::ObservedPaddock>,
    pub paddock_navigation: Option<PaddockNavigation>,
    pub goal_fan_urgency: Option<(u16, u32)>,
    pub parity: crate::ParityFrameControls,
}

impl ObservedControls {
    /// The real question before a reroll prints no price, only the TP before and after.
    pub(super) fn read_reroll_cost(
        &mut self, frame: &Frame, mapper: &ViewportMapper,
        runtime: &Mutex<crate::runtime_parity::state::RuntimeController>,
    ) {
        if let Some(uma_vision::UniversalScreenHit::FactorConfirmReroll { cost: cost @ RerollCost::Unread, .. }) = &mut self.factor_modal
            && let Some(ocr) = &runtime.lock().expect("runtime mutex poisoned").ocr
            && let Some(tp) = uma_vision::universal_modal::reroll_balance(frame, mapper, ocr)
        {
            *cost = RerollCost::Tp(tp);
        }
    }

    pub fn as_flow_input(&self) -> FlowInput<'_> {
        FlowInput {
            live_hud_turn: self.hud_turn.as_ref(),
            turn_options: &self.turn_options,
            training_entry: self.training_entry,
            selected_training: self.selected_training,
            choice_buttons: &self.choice_buttons,
            continue_button: self.continue_button,
            paid_race: self.paid_race,
            dismiss_notice: self.dismiss_notice,
            account_takeover_detected: self.account_takeover_detected,
            restriction_conflict: self.restriction_conflict,
            ..Default::default()
        }
    }
}
