//! Core domain value types for Curren Studio.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub type InstanceId = String;
pub type RunId = String;

/// Monotonic epoch incremented only when the active state data source changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SourceEpoch(pub u64);

/// Monotonic sequence assigned strictly by the single authoritative committer per session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CommitSeq(pub u64);

/// Canonical identity tuple attached to every committed game state snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotIdentity {
    pub instance_id: InstanceId,
    pub run_id: RunId,
    pub source_epoch: SourceEpoch,
    pub commit_seq: CommitSeq,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StateSource {
    #[default]
    Vision,
    None,
}

/// Controls whether Auto or HUD holds device input execution authority while sharing one state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputLease {
    Auto,
    HudReadOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SceneId {
    #[default]
    Unknown,
    StartupLogo,
    TitleStart,
    Home,
    CultivationLobby,
    Training,
    Outing,
    EventChoice,
    RaceEntry,
    CareerPlayback,
    RaceResult,
    AlarmPrompt,
    Inheritance,
    SkillPurchase,
    FactorResult,
    PrepScenario,
    PrepTrainee,
    PrepLegacy,
    PrepDeck,
    PrepConfirm,
    StaminaRecovery,
    DailyMenu,
    TeamTrials,
    DailyRace,
    LegendRace,
    ClubHall,
    LimitedShop,
    PresentsMissions,
    SystemModal,
    CraneGame,
    SkillEvolution,
    FactorConfirm,
    GachaMain,
    GachaResult,
    StoryReader,
    DownloadPrompt,
    ConnectionError,
    ClubMembers,
    VeteranRoster,
    UafConsultation,
    UafSportOverview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PixelFormat {
    Rgba8,
    Bgr8,
}

#[derive(Debug, Clone)]
pub struct Frame {
    pub frame_id: u64,
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
    pub captured_at_ms: u64,
    pub bytes: Arc<[u8]>,
}

impl Frame {
    pub fn expected_byte_len(&self) -> Option<usize> {
        let px = (self.width as usize).checked_mul(self.height as usize)?;
        px.checked_mul(self.channels())
    }

    pub fn channels(&self) -> usize {
        match self.format {
            PixelFormat::Rgba8 => 4,
            PixelFormat::Bgr8 => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsumableKind {
    CommitTraining,
    PurchaseSkill,
    RerollFactor,
    UseStaminaItem,
    BuyShopItem,
    UseAlarmClock,
    UseScenarioItem,
    LearnSong,
    UseGachaTicket,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ActionIntent {
    Tap {
        x: i32,
        y: i32,
        reason: String,
    },
    Swipe {
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        duration_ms: u32,
        reason: String,
    },
    LongPress {
        x: i32,
        y: i32,
        duration_ms: u32,
        reason: String,
    },
    ConsumableTap {
        x: i32,
        y: i32,
        consumable: ConsumableKind,
        action_key: String,
        reason: String,
    },
    Wait {
        ms: u64,
        reason: String,
    },
    Stop {
        reason: String,
    },
}
