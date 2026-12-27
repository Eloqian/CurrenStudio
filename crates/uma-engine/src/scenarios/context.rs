use super::*;

/// All controls and advisor results belong to the supplied committed turn and frame.
pub struct ScenarioContext<'a> {
    pub game: &'a CommittedSnapshot,
    pub screen: &'a ScreenSnapshot,
    pub config: &'a AppConfig,
    pub now_ms: u64,
    pub downloading: bool,
    pub flow_input: FlowInput<'a>,
    pub awaiting_receipt: bool,
    /// It predates this start and settles on any page past the old tap.
    pub(crate) receipt_resumed: bool,
    /// The last turn on which a visit to the skill list came to its end. It survives a restart.
    pub(crate) last_skill_visit: Option<u16>,
    /// The player bought by hand and pressed 继续, so this page does not stop again.
    pub(crate) skill_stop_answered: bool,
    pub scene_subpage: Option<u16>,
    pub prep: PrepObservation,
    pub skill_list: SkillListObservation,
    pub alarm: AlarmControls,
    pub outing: uma_vision::ObservedOutingModal,
    pub rule_turn: RuleTurnInput,
    pub infirmary_button: Option<Point>,
    pub race_turn: Option<&'a RaceTurnContext>,
    pub style_aptitudes: Option<[u8; 4]>,
    pub(crate) dated_race_aptitudes: (Option<u8>, Option<u8>),
    pub(crate) dated_race_plan: Option<uma_brain::RacePlanDecision>,
    /// A career goal needs today's race, whatever the player planned for other days.
    pub(crate) goal_race: Option<uma_brain::race_planner::GoalRace>,
    /// The days up to the goal were compared, so `goal_race` also says that none is needed.
    pub(crate) goal_judged: bool,
    /// No day is to spare for the placing goal, even if every race were open to her.
    pub(crate) goal_places_short: bool,
    pub planned_race_turns: Vec<u16>,
    pub skipped_optional_race_turn: bool,
    /// Turns to the next goal and the fans it still lacks.
    pub goal_fan_urgency: Option<(u16, u32)>,
    pub selected_race_id: Option<u32>,
    pub alarm_button: Option<Point>,
    pub vision_alarms_used: Option<u8>,
    pub free_alarms_used: u8,
    pub alarm_declined_this_turn: bool,
    pub alarm_prompt_consumed: bool,
    pub event_decision: Option<&'a EventDecision>,
    /// The title of the event on screen may still be drawn.
    pub event_title_due: bool,
    pub uaf: UafObservation,
    pub uaf_decision: Option<&'a uma_brain::UafDecision>,
    pub uaf_state: Option<&'a uma_core::UafTurnState>,
    /// The swaps already made on this turn.
    pub uaf_swaps: u8,
    pub uaf_has_ryoka: bool,
    pub uaf_guests: super::uaf::UafGuests,
    pub(crate) current_frame: Option<&'a uma_core::Frame>,
    pub(crate) official_page: Option<&'a uma_vision::official_auto::OfficialPage>,
}

impl<'a> ScenarioContext<'a> {
    pub fn new(
        game: &'a CommittedSnapshot,
        screen: &'a ScreenSnapshot,
        config: &'a AppConfig,
        now_ms: u64,
    ) -> Self {
        Self {
            game,
            screen,
            config,
            now_ms,
            downloading: false,
            flow_input: FlowInput::default(),
            awaiting_receipt: false,
            receipt_resumed: false,
            last_skill_visit: None,
            skill_stop_answered: false,
            scene_subpage: None,
            prep: PrepObservation::default(),
            skill_list: Default::default(),
            alarm: Default::default(),
            outing: Default::default(),
            rule_turn: RuleTurnInput::default(),
            infirmary_button: None,
            race_turn: None,
            style_aptitudes: None,
            dated_race_aptitudes: (None, None),
            dated_race_plan: None,
            goal_race: None,
            goal_judged: false,
            goal_places_short: false,
            planned_race_turns: Vec::new(),
            skipped_optional_race_turn: false,
            goal_fan_urgency: None,
            selected_race_id: None,
            alarm_button: None,
            vision_alarms_used: None,
            free_alarms_used: 0,
            alarm_declined_this_turn: false,
            alarm_prompt_consumed: false,
            event_decision: None,
            event_title_due: false,
            uaf: UafObservation::default(), uaf_decision: None, uaf_state: None, uaf_swaps: 0,
            uaf_has_ryoka: false, uaf_guests: Default::default(), current_frame: None, official_page: None,
        }
    }
}
