//! The action that ended a turn: what was sent, and what the next turn shows of it.
use super::VisionUafHistory;
use crate::{ObservedControls, vision_career::VisionCareerTracker};
use uma_core::UafSportColor;
use uma_vision::{ObservedPartner, ObservedTileDetail};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PendingUafActionKind {
    Train {
        slot: u8,
        color: Option<UafSportColor>,
        training_colors: [Option<UafSportColor>; 5],
        level_gains: [Option<u8>; 5],
        fail_rate: Option<u8>,
        stat_before: Option<u16>,
        friend_on_tile: Option<bool>,
    },
    Rest,
    Outing {
        is_friend: Option<bool>,
    },
    /// The registration was confirmed. The finish has not been seen yet.
    RegisteredRace,
    ObservedRace,
    /// With 都留岐凉花 or with another friend, whose name was not read. Only hers raises the
    /// sports, so the level totals of the next turn tell.
    OutingWithSomeone,
    Infirmary,
}

impl PendingUafActionKind {
    /// A sent training has its ledger entry and a finish was seen. The player can
    /// still take back everything else.
    pub fn is_committed(&self) -> bool {
        matches!(self, Self::Train { .. } | Self::ObservedRace)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct PendingUafAction {
    pub turn1: u16,
    pub kind: PendingUafActionKind,
}

/// Every training raises its sport by at least this much.
pub(super) const BASE_GAIN: u8 = 3;
/// What the turn after a rest, an outing or a race adds to every training.
const RESTED_GAIN: u8 = 3;
/// Added by the number of support cards on the training.
const CARD_GAIN: [u8; 6] = [0, 1, 2, 2, 3, 3];
/// R9 level gain with five linked cards, friendship and the post-rest bonus.
pub(crate) const MAX_SPORT_GAIN: u8 = 2 * (BASE_GAIN + CARD_GAIN[5]) + 5 + RESTED_GAIN;

/// The most this training can gain in the turn after a training. A friendship
/// training doubles the gain, and a card of the scenario adds one more.
fn most_after_training(partners: &[ObservedPartner], types: &[Option<u8>; 6]) -> Option<u8> {
    if !VisionUafHistory::identified_partners(partners) {
        return None;
    }
    let cards = || partners.iter().filter(|p| p.npc_slot.is_none());
    let n = cards().count();
    let gain = BASE_GAIN + CARD_GAIN.get(n)?;
    // A group shines at any bond.
    let group = |p: &ObservedPartner| p.deck_slot.is_some_and(|slot| types[slot] == Some(6));
    let may_shine = cards().any(|p| p.is_rainbow != Some(false)
        && (group(p) || p.bond_pct.is_none_or(|b| b >= 80)));
    // A recorded training with just the scenario's Ryoka showed +4. Allow the
    // extra level in this upper bound without counting her as a support card.
    let ryoka = partners.iter().any(|p| p.npc_slot == Some(2));
    Some(if may_shine { 2 * gain } else { gain } + n as u8 + u8::from(ryoka))
}

impl VisionCareerTracker {
    /// A training of this turn as it stands on its page.
    pub(crate) fn training_kind(&self, slot: u8) -> Option<PendingUafActionKind> {
        let (b, history) = (self.bundle.as_ref()?, &self.uaf.history);
        let i = usize::from(slot);
        let tile = b.tiles.get(i)?.as_ref();
        Some(PendingUafActionKind::Train {
            slot,
            color: history.training_colors[i],
            training_colors: history.training_colors,
            level_gains: std::array::from_fn(|i| history.level_gain(i, b.turn)),
            fail_rate: tile.and_then(|t| t.fail_rate),
            stat_before: b.stats[i],
            friend_on_tile: crate::vision_uaf_state::friend_on_tile(&self.deck_slots, tile),
        })
    }

    /// How a turn ended is not certain: the program was closed and the player could act as well,
    /// or a name was not read. The action only counts while the level totals of the new turn
    /// fit it, then the other one that the history before still holds, then none. Nothing else
    /// of the history is read before the first page with totals.
    pub(crate) fn check_restored_action(&mut self, controls: &ObservedControls) -> bool {
        let shown = match (&controls.uaf.lobby, &controls.uaf.training, &controls.uaf.overview) {
            (Some(lobby), ..) => lobby.color_totals,
            (_, Some(training), _) => training.color_totals,
            (.., Some(overview)) if overview.visible => self.uaf.evidence.read_overview(overview),
            _ => return false,
        };
        for (c, (seen, now)) in self.uaf.evidence.totals.iter_mut().zip(shown).enumerate() {
            // A corrected sidebar total rules out fragments collected under the old one.
            if controls.uaf.overview.is_none() && crate::vision_assemble::differs(*seen, now) {
                self.uaf.evidence.overview[c * 5..][..5].fill(None);
            }
            *seen = now.or(*seen);
        }
        let evidence = self.uaf.evidence;
        let (Some(b), Some(mut before)) = (&self.bundle, self.uaf.before_restored_action.take()) else {
            return false;
        };
        let turn = b.turn;
        let hers = evidence.company(&before);
        let differs = |history: &VisionUafHistory| hers == Some(!history.doubt.with_her)
            || history.color_totals.iter().zip(evidence.totals)
                .any(|(known, shown)| known.zip(shown).is_some_and(|(known, shown)| known != shown));
        let mut changed = false;
        while differs(&self.uaf.history) {
            let other = before.pending_action.is_some();
            self.uaf.history = (*before).clone();
            before.pending_action = None;
            crate::vision_career_uaf::advance_uaf_turn(self, turn - 1, turn, controls);
            self.uaf.evidence = evidence;
            self.keep_listed();
            changed = true;
            if !other {
                return true;
            }
        }
        // Totals that nothing can be compared with confirm nothing, and one that is still unread
        // can deny it all.
        let agreed = if self.uaf.history.doubt.with_her { hers == Some(true) }
            else { hers == Some(false) || before.friend_cannot_come(&self.deck_slots, turn - 1) };
        if !agreed || evidence.totals.contains(&None) {
            self.uaf.before_restored_action = Some(before);
        }
        changed
    }

    /// Whether she came along on the turn before `turn1` is not proved, so her outings may be one off.
    pub(crate) fn friend_unproven(&self, turn1: u16) -> bool {
        self.uaf.before_restored_action.as_ref().is_some_and(|before| {
            self.uaf.evidence.company(before).is_none()
                && (self.uaf.history.doubt.with_her || !before.friend_cannot_come(&self.deck_slots, turn1 - 1))
        })
    }

    /// The button keeps its badge while an outing with her is left. That holds whatever is open
    /// about the turn before.
    pub(crate) fn friend_finished(&self) -> bool {
        self.uaf.history.friend_badge == Some(false)
            && self.uaf.before_restored_action.as_ref().is_some_and(|before| before.friend_stage == Some(2))
    }

    /// The outing list has told her outings. It says nothing else about the turn before.
    pub(crate) fn settle_friend(&mut self, done: u8) {
        self.uaf.evidence.listed = Some(done);
        self.keep_listed();
    }

    fn keep_listed(&mut self) {
        if let Some(done) = self.uaf.evidence.listed {
            let history = &mut self.uaf.history;
            (history.friend_outings_used, history.friend_stage, history.doubt.gap) = (Some(done), Some(2), None);
        }
    }
}

/// What this turn has shown about the one before it.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct TurnEvidence {
    /// An effect can hide a different total in every picture.
    pub(crate) totals: [Option<u16>; 3],
    /// Unconfirmed cells stay local to this turn and never enter the checkpoint.
    #[serde(skip)]
    pub(super) overview: [Option<u8>; 15],
    /// Finished outings on the list.
    listed: Option<u8>,
}

impl TurnEvidence {
    pub(crate) fn valid(&self) -> bool {
        self.listed.is_none_or(|done| done <= 5) && self.totals.iter().flatten().all(|&total| total <= 500)
    }

    /// Whether she came along on the turn that began with `before`.
    fn company(&self, before: &VisionUafHistory) -> Option<bool> {
        self.listed.zip(before.friend_outings_used).map(|(done, used)| done > used)
            .or_else(|| before.came_along(self.totals))
    }
}

impl VisionCareerTracker {
    /// Somebody else is taken as the one who came along, and the history before is kept with her.
    pub(crate) fn suppose_who_came_along(&mut self) {
        let history = &mut self.uaf.history;
        let Some(sent) = history.pending_action.take_if(|a| a.kind == PendingUafActionKind::OutingWithSomeone) else { return };
        let with = |friend| Some(PendingUafAction { kind: PendingUafActionKind::Outing { is_friend: Some(friend) }, ..sent });
        self.uaf.before_restored_action = Some(Box::new(VisionUafHistory { pending_action: with(true), ..history.clone() }));
        history.pending_action = with(false);
    }
}

impl VisionUafHistory {
    /// An uncapped gain can rule out a training, a rest, or neither. Opposing
    /// readings belong to this board and must be checked before comparing histories.
    pub(crate) fn previous_from_gains(
        &self, turn1: u16, tiles: &[Option<ObservedTileDetail>; 5], types: &[Option<u8>; 6],
    ) -> Result<Option<bool>, u8> {
        if turn1 < 2 {
            return Ok(None);
        }
        let current_level = |i: usize| {
            let sport = self.training_colors[i]?.index() * 5 + i;
            self.sport_levels[sport].filter(|_| self.sport_level_last_turn[sport] == Some(turn1))
        };
        let (mut trained, mut rested) = (0, 0);
        let (mut complete, mut capped) = (true, false);
        for (i, tile) in tiles.iter().enumerate() {
            let Some((level, gain)) = current_level(i).zip(self.level_gain(i, turn1)) else {
                complete = false;
                continue;
            };
            let most = tile.as_ref().and_then(|t| most_after_training(&t.partners, types));
            complete &= most.is_some();
            // A gain cut short at 100 says nothing about the previous action.
            if level.saturating_add(gain) >= 100 {
                capped = true;
                continue;
            }
            if gain < BASE_GAIN + RESTED_GAIN {
                trained |= 1 << i;
            }
            if most.is_some_and(|limit| gain > limit) {
                rested |= 1 << i;
            }
        }
        // A later page can still contradict a partial reading. A rest also
        // needs every gain uncapped, as a missed partner can look like a bonus.
        match (trained, rested) {
            (0, 0) => Ok(None),
            (_, 0) => Ok(complete.then_some(false)),
            (0, _) => Ok((complete && !capped).then_some(true)),
            _ => Err(match self.last_turn_not_train {
                Some(false) => rested,
                Some(true) => trained,
                None => trained | rested,
            }),
        }
    }

    pub(crate) fn read_previous_action(
        &mut self, turn1: u16, tiles: &[Option<ObservedTileDetail>; 5], types: &[Option<u8>; 6],
    ) {
        if self.last_turn_not_train.is_none()
            && let Ok(Some(rested)) = self.previous_from_gains(turn1, tiles, types)
        {
            self.last_turn_not_train = Some(rested);
            if !rested && !self.races.contains_key(&(turn1 - 1)) {
                self.non_race_turns |= 1u128 << (turn1 - 2);
            }
        }
    }
}

#[cfg(test)]
#[path = "vision_uaf_action_tests.rs"]
mod tests;
