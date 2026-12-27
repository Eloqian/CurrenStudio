//! Grades, observations and running styles used by skill planning.
use serde::{Deserialize, Serialize};

/// Strict aptitude grade enum (`G=0..S=7`). Game DB values are `1..=8` (`raw - 1`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Aptitude {
    G = 0,
    F = 1,
    E = 2,
    D = 3,
    C = 4,
    B = 5,
    A = 6,
    S = 7,
}

impl Aptitude {
    /// Parses a `1..=8` game DB aptitude integer; rejects `0` and `>= 9`.
    pub fn from_game_db(raw: u8) -> Option<Self> {
        raw.checked_sub(1).and_then(Self::from_u8)
    }

    /// Parses a `0..=7` canonical aptitude integer (`G=0..S=7`).
    pub fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::G),
            1 => Some(Self::F),
            2 => Some(Self::E),
            3 => Some(Self::D),
            4 => Some(Self::C),
            5 => Some(Self::B),
            6 => Some(Self::A),
            7 => Some(Self::S),
            _ => None,
        }
    }

    /// Parses a case-insensitive single letter (`G..S`).
    pub fn from_letter(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "G" => Some(Self::G),
            "F" => Some(Self::F),
            "E" => Some(Self::E),
            "D" => Some(Self::D),
            "C" => Some(Self::C),
            "B" => Some(Self::B),
            "A" => Some(Self::A),
            "S" => Some(Self::S),
            _ => None,
        }
    }

    pub fn as_letter(self) -> &'static str {
        match self {
            Self::G => "G",
            Self::F => "F",
            Self::E => "E",
            Self::D => "D",
            Self::C => "C",
            Self::B => "B",
            Self::A => "A",
            Self::S => "S",
        }
    }
}

/// Optional visual aptitude readings; `None` must never be silently replaced with `Aptitude::A`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ObservedAptitudes {
    pub surface: Option<Aptitude>,
    pub distance: Option<Aptitude>,
    pub strategy: Option<Aptitude>,
}

/// Fully validated aptitude triple required for Warhorse race scoring.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ResolvedAptitudes {
    pub surface: Aptitude,
    pub distance: Aptitude,
    pub strategy: Aptitude,
}

impl ObservedAptitudes {
    pub const fn all(surface: Aptitude, distance: Aptitude, strategy: Aptitude) -> Self {
        Self {
            surface: Some(surface),
            distance: Some(distance),
            strategy: Some(strategy),
        }
    }

    pub fn missing_fields(&self) -> Vec<&'static str> {
        let mut missing = Vec::new();
        if self.surface.is_none() {
            missing.push("surface_aptitude");
        }
        if self.distance.is_none() {
            missing.push("distance_aptitude");
        }
        if self.strategy.is_none() {
            missing.push("strategy_aptitude");
        }
        missing
    }

    /// Resolves observed aptitudes under `policy`.
    /// Returns `Ok((None, warnings))` only under `DegradeToBreederFactorOnly` when `!require_for_race`.
    pub fn resolve(
        &self,
        policy: MissingAptitudePolicy,
        require_for_race: bool,
    ) -> Result<(Option<ResolvedAptitudes>, Vec<String>), Vec<&'static str>> {
        if let (Some(surface), Some(distance), Some(strategy)) =
            (self.surface, self.distance, self.strategy)
        {
            return Ok((
                Some(ResolvedAptitudes {
                    surface,
                    distance,
                    strategy,
                }),
                Vec::new(),
            ));
        }
        let missing = self.missing_fields();
        match policy {
            MissingAptitudePolicy::FailClosed => Err(missing),
            MissingAptitudePolicy::ExplicitUserOverride(ovr) => {
                let surface = self.surface.or(ovr.surface);
                let distance = self.distance.or(ovr.distance);
                let strategy = self.strategy.or(ovr.strategy);
                match (surface, distance, strategy) {
                    (Some(surface), Some(distance), Some(strategy)) => Ok((
                        Some(ResolvedAptitudes {
                            surface,
                            distance,
                            strategy,
                        }),
                        vec![format!(
                            "WarningCode::ExplicitAptitudeOverrideUsed:{}",
                            missing.join(",")
                        )],
                    )),
                    _ => Err(ObservedAptitudes {
                        surface,
                        distance,
                        strategy,
                    }
                    .missing_fields()),
                }
            }
            MissingAptitudePolicy::DegradeToBreederFactorOnly => {
                if require_for_race {
                    Err(missing)
                } else {
                    Ok((
                        None,
                        vec![format!(
                            "WarningCode::MissingVisualAptitude:{}",
                            missing.join(",")
                        )],
                    ))
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MissingAptitudePolicy {
    /// Default: fail closed without substituting `Aptitude::A`.
    #[default]
    FailClosed,
    /// Allowed only when the user explicitly pins every missing aptitude in config; emits warning.
    ExplicitUserOverride(ObservedAptitudes),
    /// Allowed only for Breeder mode when `min_bashin_floor == 0.0`; emits warning.
    DegradeToBreederFactorOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RunningStrategy {
    Nige,
    Senkou,
    Sasi,
    Oikomi,
    Oonige,
}

impl RunningStrategy {
    /// Strictly parses a running strategy name without defaulting unknown strings.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "NIGE" | "FRONT" => Some(Self::Nige),
            "SENKO" | "SENKOU" | "PACE" => Some(Self::Senkou),
            "SASI" | "SASHI" | "LATE" => Some(Self::Sasi),
            "OIKOMI" | "END" => Some(Self::Oikomi),
            "OONIGE" => Some(Self::Oonige),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Nige => "NIGE",
            Self::Senkou => "SENKOU",
            Self::Sasi => "SASI",
            Self::Oikomi => "OIKOMI",
            Self::Oonige => "OONIGE",
        }
    }

    pub fn style_idx(self) -> u8 {
        match self {
            Self::Nige | Self::Oonige => 0,
            Self::Senkou => 1,
            Self::Sasi => 2,
            Self::Oikomi => 3,
        }
    }

    pub fn is_oonige(self) -> bool {
        self == Self::Oonige
    }
}
