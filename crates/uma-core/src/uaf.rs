//! Pure-vision domain types for the UAF Ready! Set! GO! scenario (`scenario_id = 7`).
//!
//! Same-turn consultations re-color training tiles without advancing `turn`; callers must
//! bump `input_rev` on `VisionTurnBundle` / `StateCommitter` whenever observed UAF fields change.

use serde::{Deserialize, Serialize};

/// The three UAF sport link colors (15 sports = 3 colors × 5 training stats).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UafSportColor {
    Blue,
    Red,
    Yellow,
}

impl UafSportColor {
    pub const ALL: [Self; 3] = [Self::Blue, Self::Red, Self::Yellow];

    pub const fn index(self) -> usize {
        match self {
            Self::Blue => 0,
            Self::Red => 1,
            Self::Yellow => 2,
        }
    }

    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Blue),
            1 => Some(Self::Red),
            2 => Some(Self::Yellow),
            _ => None,
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Blue => "blue",
            Self::Red => "red",
            Self::Yellow => "yellow",
        }
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug {
            "blue" => Some(Self::Blue),
            "red" => Some(Self::Red),
            "yellow" => Some(Self::Yellow),
            _ => None,
        }
    }
}

/// 1-based turns on which the 5 UAF tournaments occur (0-based: 23, 35, 47, 59, 71).
pub const UAF_TOURNAMENT_TURNS_1BASED: [u16; 5] = [24, 36, 48, 60, 72];
/// 1-based turns on which `consultations_remaining` resets (non-stacking) to 3 at turn end.
pub const UAF_CONSULT_RESET_TURNS_1BASED: [u16; 6] = [12, 24, 36, 48, 60, 72];
/// Qualifying sport level thresholds for tournaments 0..5.
pub const UAF_TOURNAMENT_TARGETS: [u8; 5] = [10, 20, 30, 40, 50];
/// Link trainee base IDs (`uma_id / 100` when `> 100_000`).
pub const UAF_LINK_CHARA_IDS: [i32; 6] = [9044, 1027, 1035, 1048, 1072, 1077];

pub const fn uaf_is_link_uma(uma_id: i32) -> bool {
    let chara = if uma_id > 100_000 { uma_id / 100 } else { uma_id };
    matches!(chara, 9044 | 1027 | 1035 | 1048 | 1072 | 1077)
}

/// Number of UAF tournaments strictly completed prior to 1-based `turn1` (`turn1 = 1..=78`).
pub const fn uaf_completed_tournaments(turn1: u16) -> usize {
    let mut count = 0;
    let mut i = 0;
    while i < UAF_TOURNAMENT_TURNS_1BASED.len() {
        if turn1 > UAF_TOURNAMENT_TURNS_1BASED[i] {
            count += 1;
        }
        i += 1;
    }
    count
}

/// Target sport level for the next upcoming tournament (0 during Finals `turn1 >= 73`).
pub const fn uaf_next_tournament_target(turn1: u16) -> u8 {
    let turn0 = turn1.saturating_sub(1);
    let block = turn0 / 12;
    if block == 0 {
        10
    } else if block <= 5 {
        (block * 10) as u8
    } else {
        0
    }
}

/// Year-2 (`37..=40`) and Year-3 (`61..=64`) 1-based summer camp turns.
pub const fn uaf_is_summer_camp(turn1: u16) -> bool {
    (turn1 >= 37 && turn1 <= 40) || (turn1 >= 61 && turn1 <= 64)
}

/// Canonical 10-way consultation code (`0..=9`) matching the 53-action UAF policy space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum UafConsultationKind {
    #[default]
    None = 0,
    BlueToRed = 1,
    BlueToYellow = 2,
    RedToBlue = 3,
    RedToYellow = 4,
    YellowToBlue = 5,
    YellowToRed = 6,
    AllToBlue = 7,
    AllToRed = 8,
    AllToYellow = 9,
}

impl UafConsultationKind {
    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::None),
            1 => Some(Self::BlueToRed),
            2 => Some(Self::BlueToYellow),
            3 => Some(Self::RedToBlue),
            4 => Some(Self::RedToYellow),
            5 => Some(Self::YellowToBlue),
            6 => Some(Self::YellowToRed),
            7 => Some(Self::AllToBlue),
            8 => Some(Self::AllToRed),
            9 => Some(Self::AllToYellow),
            _ => None,
        }
    }

    pub const fn code(self) -> u8 {
        self as u8
    }

    pub const fn cost(self) -> u8 {
        match self {
            Self::None => 0,
            Self::BlueToRed
            | Self::BlueToYellow
            | Self::RedToBlue
            | Self::RedToYellow
            | Self::YellowToBlue
            | Self::YellowToRed => 1,
            Self::AllToBlue | Self::AllToRed | Self::AllToYellow => 2,
        }
    }

    pub const fn target_color(self) -> Option<UafSportColor> {
        use UafSportColor::{Blue, Red, Yellow};
        match self {
            Self::None => None,
            Self::RedToBlue | Self::YellowToBlue | Self::AllToBlue => Some(Blue),
            Self::BlueToRed | Self::YellowToRed | Self::AllToRed => Some(Red),
            Self::BlueToYellow | Self::RedToYellow | Self::AllToYellow => Some(Yellow),
        }
    }

    pub const fn atomic_steps(self) -> &'static [(UafSportColor, UafSportColor)] {
        use UafSportColor::{Blue, Red, Yellow};
        match self {
            Self::None => &[],
            Self::BlueToRed => &[(Blue, Red)],
            Self::BlueToYellow => &[(Blue, Yellow)],
            Self::RedToBlue => &[(Red, Blue)],
            Self::RedToYellow => &[(Red, Yellow)],
            Self::YellowToBlue => &[(Yellow, Blue)],
            Self::YellowToRed => &[(Yellow, Red)],
            Self::AllToBlue => &[(Red, Blue), (Yellow, Blue)],
            Self::AllToRed => &[(Blue, Red), (Yellow, Red)],
            Self::AllToYellow => &[(Blue, Yellow), (Red, Yellow)],
        }
    }
}

/// 53-action UAF policy space (`0..=49` consultation × train, `50` rest, `51` outing, `52` race).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UafAction {
    Train {
        consultation: UafConsultationKind,
        slot: u8,
    },
    Rest,
    Outing,
    Race,
}

impl UafAction {
    pub const COUNT: usize = 53;

    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0..=49 => match UafConsultationKind::from_code((index / 5) as u8) {
                Some(consultation) => Some(Self::Train {
                    consultation,
                    slot: (index % 5) as u8,
                }),
                None => None,
            },
            50 => Some(Self::Rest),
            51 => Some(Self::Outing),
            52 => Some(Self::Race),
            _ => None,
        }
    }

    pub const fn to_index(self) -> Option<usize> {
        match self {
            Self::Train { consultation, slot } if slot < 5 => {
                Some((consultation.code() as usize) * 5 + (slot as usize))
            }
            Self::Train { .. } => None,
            Self::Rest => Some(50),
            Self::Outing => Some(51),
            Self::Race => Some(52),
        }
    }
}

/// Observable UAF turn-local and persisted sport-level state (unknown fields stay `None`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UafTurnState {
    /// Observed levels for the 15 sports (3 color groups × 5 stats), indexed `color * 5 + stat`.
    pub sport_levels: [Option<u8>; 15],
    /// Aggregate color totals `[blue, red, yellow]` when read from the sport panel or derived.
    pub color_totals: [Option<u16>; 3],
    /// Remaining same-turn consultation uses (`None` until observed).
    pub consultations_remaining: Option<u8>,
    /// Current color assigned to each of the 5 training tiles `[spd, sta, pow, guts, wit]`.
    pub training_colors: [Option<UafSportColor>; 5],
    /// Whether each color's heat-up state is currently active `[blue, red, yellow]`.
    pub heat_active: [Option<bool>; 3],
    /// Monotonic revision bumped on same-turn refreshes (e.g., consultation color swaps).
    pub input_rev: u64,
}
