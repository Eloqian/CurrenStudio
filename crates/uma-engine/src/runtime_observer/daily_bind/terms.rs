//! Optional calibrated controls. A generic recovery button or donation row is
//! never enough to construct an actionable quote.
use super::{evidence::Evidence, *};
use crate::{ArenaEvidence, ClubEvidence, RpQuote};

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ClubControl {
    Membership {
        active_request: ColorMarker,
        cooldown_ms: AnchoredRegion,
    },
    NoClub,
    Reward,
    Request {
        shoe: u8,
    },
    Requested {
        shoe: u8,
    },
    Donation {
        shoe: u8,
        recipient: AnchoredRegion,
        stock: AnchoredRegion,
        quantity: AnchoredRegion,
    },
    Donated {
        shoe: u8,
        recipient: AnchoredRegion,
    },
    End,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ClubSpec {
    pub button: ButtonSpec,
    #[serde(flatten)]
    pub cue: ClubControl,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RecoverySpec {
    pub button: ButtonSpec,
    pub confirmation: bool,
    pub quantity: AnchoredRegion,
    pub balance: AnchoredRegion,
    pub restored: AnchoredRegion,
    pub item: u32,
}

impl Evidence<'_> {
    pub(super) fn terms(
        &self,
        scene: SceneId,
        cfg: &DailySceneLayout,
        controls: &mut ObservedControls,
    ) {
        let mut add = |choice, p| {
            controls
                .daily_choices
                .get_or_insert_default()
                .push((choice, p))
        };
        match scene {
            SceneId::ClubHall => {
                for spec in &cfg.club_controls {
                    if let Some(p) = self.point(&spec.button)
                        && let Some(cue) = self.club(&spec.cue)
                    {
                        add(DailyChoice::Club(cue), p);
                    }
                }
            }
            SceneId::StaminaRecovery => {
                for spec in &cfg.recovery_quotes {
                    if let Some(p) = self.point(&spec.button)
                        && let Some(quote) = self.quote_rp(spec)
                    {
                        let frame_id = self.frame.frame_id;
                        let cue = if spec.confirmation {
                            ArenaEvidence::Confirm { quote, frame_id }
                        } else {
                            ArenaEvidence::Select { quote, frame_id }
                        };
                        add(DailyChoice::Arena(cue), p);
                    }
                }
            }
            _ => {}
        }
    }

    fn club(&self, cue: &ClubControl) -> Option<ClubEvidence> {
        use ClubControl as C;
        use ClubEvidence as E;
        Some(match *cue {
            C::Membership {
                ref active_request,
                cooldown_ms,
            } => E::Member {
                active_request: active_request.observe(self.frame, self.mapper),
                cooldown_ms: self.number(cooldown_ms).map(u64::from),
            },
            C::NoClub => E::NoClub,
            C::Reward => E::Reward,
            C::Request { shoe } => E::Request(shoe),
            C::Requested { shoe } => E::Requested(Some(shoe)),
            C::Donation {
                shoe,
                recipient,
                stock,
                quantity,
            } => E::Donation {
                shoe,
                recipient: self.identity(recipient)?.0,
                stock: self.number(stock),
                quantity: self.number(quantity)?,
                enabled: true,
            },
            C::Donated { shoe, recipient } => E::Donated {
                shoe,
                recipient: self.identity(recipient)?.0,
            },
            C::End => E::End,
        })
    }

    fn quote_rp(&self, spec: &RecoverySpec) -> Option<RpQuote> {
        Some(RpQuote {
            item: spec.item,
            quantity: u16::try_from(self.number(spec.quantity)?).ok()?,
            balance: self.number(spec.balance)?,
            restored: u16::try_from(self.number(spec.restored)?).ok()?,
        })
    }
}
