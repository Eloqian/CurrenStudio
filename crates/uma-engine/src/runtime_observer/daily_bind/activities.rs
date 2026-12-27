//! Page-specific cues. Constant fields describe the identity of the matched
//! control. Variable identities and counts always come from this frame.
use super::{evidence::Evidence, *};
use crate::{
    ArenaEvidence as Arena, ClaimOutcome, ClaimTab, CollectionEvidence,
    RaceEvidence as Race, TicketRace,
};

#[derive(Debug, Clone, Deserialize)]
pub struct ActivityControl {
    pub indicator: ButtonSpec,
    #[serde(flatten)]
    pub cue: Cue,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Cue {
    TabResult {
        tab: ClaimTab,
        outcome: ClaimOutcome,
    },
    GiftOpponent {
        slot: u8,
        gift: ColorMarker,
    },
    ArenaLineup {
        slot: u8,
        stock: AnchoredRegion,
        selected: ColorMarker,
        boost: ColorMarker,
        toggle: Option<Box<ButtonSpec>>,
    },
    ArenaResult {
        slot: u8,
    },
    ArenaReward,
    OpenRecovery,
    Difficulty {
        race: DailyRaceKind,
        level: u8,
    },
    DailyTickets {
        race: DailyRaceKind,
        difficulty: u8,
        quantity: AnchoredRegion,
        stage: TicketStage,
    },
    LegendClosed {
        limited: bool,
    },
    LegendDone {
        slot: u8,
        limited: bool,
    },
    Challengers {
        limited: bool,
        identity: AnchoredRegion,
    },
    Runners {
        slot: u8,
        limited: bool,
        eligible: ColorMarker,
    },
    FilterEligible,
    EmptyRoster,
    Runner {
        identity: AnchoredRegion,
    },
    LegendTickets {
        slot: u8,
        limited: bool,
        runner: AnchoredRegion,
        reward: bool,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TicketStage {
    Quantity,
    Entry,
    Reward,
}

impl Evidence<'_> {
    pub(super) fn activities(
        &self,
        scene: SceneId,
        cfg: &DailySceneLayout,
        c: &mut ObservedControls,
    ) {
        let mut page = None;
        for spec in &cfg.activities {
            let Some(p) = self.point(&spec.indicator) else {
                continue;
            };
            if scene == SceneId::LegendRace && matches!(spec.cue, Cue::Challengers { .. }) {
                let (scroll, last) =
                    next_page_scroll(self.frame, self.mapper, cfg.scroll_viewport, cfg.scrollbar);
                c.next_daily_page = scroll;
                page = (last || scroll.is_some()).then_some(last);
            }
            if let Some(choice) = self.activity(&spec.cue, page) {
                c.daily_choices.get_or_insert_default().push((choice, p));
            }
        }
    }

    fn activity(&self, cue: &Cue, last: Option<bool>) -> Option<DailyChoice> {
        use Cue::*;
        let flag = |m: &ColorMarker| m.observe(self.frame, self.mapper);
        let id = |r| self.identity(r).map(|(sig, _)| sig);
        let race = DailyChoice::RaceEvidence;
        let arena = DailyChoice::Arena;
        Some(match *cue {
            TabResult { tab, outcome } => {
                DailyChoice::Collection(CollectionEvidence::Outcome(tab, outcome))
            }
            GiftOpponent { slot, ref gift } => arena(Arena::Opponent {
                slot,
                gift: flag(gift),
            }),
            ArenaLineup {
                slot,
                stock,
                ref selected,
                ref boost,
                ref toggle,
            } => arena(Arena::Lineup {
                slot,
                stock: self.number(stock),
                selected: flag(selected)?,
                boost: flag(boost),
                toggle: toggle.as_ref().and_then(|b| self.point(b)),
            }),
            ArenaResult { slot } => arena(Arena::Result { slot }),
            ArenaReward => arena(Arena::Reward),
            OpenRecovery => arena(Arena::OpenRecovery),
            Difficulty { race: kind, level } => race(Race::Difficulty { kind, level }),
            DailyTickets {
                race: kind,
                difficulty,
                quantity,
                ref stage,
            } => {
                let entry = TicketRace::Daily {
                    kind,
                    difficulty,
                    quantity: self.number(quantity)?,
                };
                race(match stage {
                    TicketStage::Quantity => Race::ChooseQuantity(entry),
                    TicketStage::Entry => Race::TicketEntry(entry),
                    TicketStage::Reward => Race::Reward(entry),
                })
            }
            LegendClosed { limited } => race(Race::LegendClosed { limited }),
            LegendDone { slot, limited } => race(Race::LegendDone { slot, limited }),
            Challengers { limited, identity } => race(Race::Challengers {
                limited,
                page: id(identity)?,
                last: last?,
            }),
            Runners {
                slot,
                limited,
                ref eligible,
            } => race(Race::Runners {
                slot,
                limited,
                eligible_only: flag(eligible)?,
            }),
            FilterEligible => race(Race::FilterEligible),
            EmptyRoster => race(Race::EmptyRoster),
            Runner { identity } => race(Race::Runner(id(identity)?)),
            LegendTickets {
                slot,
                limited,
                runner,
                reward,
            } => {
                let entry = TicketRace::Legend {
                    slot,
                    limited,
                    runner: id(runner)?,
                };
                race(if reward {
                    Race::Reward(entry)
                } else {
                    Race::TicketEntry(entry)
                })
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ticket_control_requires_readable_quantity() {
        let frame = Frame {
            width: 180,
            height: 320,
            format: uma_core::PixelFormat::Rgba8,
            frame_id: 1,
            captured_at_ms: 0,
            bytes: [255u8; 4].repeat(180 * 320).into(),
        };
        let mapper = ViewportMapper::from_size(180, 320).unwrap();
        let cue = Cue::DailyTickets {
            race: DailyRaceKind::Money,
            difficulty: 2,
            quantity: AnchoredRegion {
                corners: [0., 0., 1., 1.],
                zone: AnchorZone::Scale,
            },
            stage: TicketStage::Entry,
        };
        for (text, expected) in [("?", None), ("1 2", None), ("2", Some(2))] {
            let boxes = [OcrTextBox {
                text: text.into(),
                confidence: 1.,
                rect_px: StageRect {
                    x: 10,
                    y: 10,
                    width: 20,
                    height: 10,
                },
            }];
            let e = Evidence {
                frame: &frame,
                mapper: &mapper,
                boxes: &boxes,
                confidence: 0.9,
            };
            assert_eq!(
                e.activity(&cue, None),
                expected.map(|quantity| DailyChoice::RaceEvidence(Race::TicketEntry(
                    TicketRace::Daily {
                        kind: DailyRaceKind::Money,
                        difficulty: 2,
                        quantity
                    }
                )))
            );
        }
    }
}
