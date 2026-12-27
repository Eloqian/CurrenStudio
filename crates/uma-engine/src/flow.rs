use uma_core::{ActionIntent, ConsumableKind, SnapshotIdentity};

/// Coordinates of a control identified on the current settled frame, in device pixels.
pub type Point = (i32, i32);

#[derive(Clone)]
pub struct TurnOption {
    /// Daemon action index, including SS/SSS, rest, outings and race entry.
    pub train: i32,
    /// The lobby entry or training slot actually visible on this frame.
    pub target: Point,
    pub visual_score: Option<i32>,
    /// An irreversible lobby confirmation, if this control spends a resource.
    pub consumes: Option<ConsumableKind>,
}

#[derive(Clone)]
pub struct SkillScreen<'a> {
    /// Ordered (skill_id, cost) projection of the planner's PurchaseStep sequence.
    pub purchase_path: &'a [(u32, u32)],
    /// Exact prefix confirmed by game receipts, including replaced prerequisite skills.
    pub purchased: &'a [(u32, u32)],
    pub offers: &'a [(u32, u32, Point)],
    pub finish: Point,
}

/// Only controls resolved for this frame are supplied. Missing controls produce no coordinates.
#[derive(Clone, Default)]
pub struct FlowInput<'a> {
    pub live_hud_turn: Option<&'a uma_vision::VisionTurnObservation>,
    pub turn_options: &'a [TurnOption],
    /// Optional Lobby button entering the Training screen.
    pub training_entry: Option<Point>,
    /// Unknown selection cannot safely distinguish a preview tap from a confirmation.
    pub selected_training: Option<i32>,
    pub event_choices: Option<&'a [i64]>,
    pub preferred_choice: Option<i64>,
    pub choice_buttons: &'a [(i64, Point)],
    pub skills: Option<SkillScreen<'a>>,
    /// A recognized navigation, inheritance or race button.
    pub continue_button: Option<Point>,
    /// Some(false) proves free entry. Some(true) identifies a paid offer.
    pub paid_race: Option<bool>,
    /// Set only for a positively identified informational notice with a close button.
    pub dismiss_notice: Option<Point>,
    /// True when the settled frame positively shows a multi-device login takeover prompt.
    pub account_takeover_detected: bool,
    /// True when domestic training restriction markers contradict each other on this frame.
    pub restriction_conflict: bool,
}

pub struct FlowDecision {
    pub identity: SnapshotIdentity,
    pub frame_id: u64,
    pub intent: ActionIntent,
    pub stall: crate::StallReport,
}

pub struct BatchPolicy {
    pub max_runs: u32,
}

impl Default for BatchPolicy {
    fn default() -> Self {
        Self {
            max_runs: 1,
        }
    }
}
