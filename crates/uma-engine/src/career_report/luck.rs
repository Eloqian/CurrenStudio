//! Compare consecutive forecasts only after identifying what the player actually did.
//! No choice, resource approval or retry reads this state.
use super::{CareerLog, LuckPoint};
use crate::vision_uaf_state::{PendingUafActionKind as Kind, VisionUafHistory};
use uma_brain::{UafDecision, UafTurnInput, uaf_search::UafForecast};
use uma_core::{UafAction, UafSportColor};

/// Units used by the search's display forecast, independent of the training target.
const POINT_VALUE: f64 = 2.02;

#[derive(Debug)]
struct Board {
    turn: u16,
    objective: String,
    forecast: UafForecast,
    colours: [Option<UafSportColor>; 5],
    remaining: Option<u8>,
    races: [bool; 78],
    skill_pt: Option<u32>,
    spent: u32,
    gain: Option<f64>,
    training: Option<u8>,
}

impl Board {
    fn applies(&self, action: UafAction, played: &Kind, remaining: Option<u8>) -> bool {
        match (action, played) {
            (UafAction::Train { consultation, slot }, Kind::Train { slot: picked, training_colors, .. }) => {
                if slot != *picked || self.remaining.zip(remaining)
                    .is_some_and(|(a, b)| b.checked_add(consultation.cost()) != Some(a))
                {
                    return false;
                }
                let mut colours = self.colours;
                for &(from, to) in consultation.atomic_steps() {
                    for c in &mut colours {
                        if *c == Some(from) { *c = Some(to); }
                    }
                }
                colours == *training_colors && !colours.contains(&None)
            }
            (UafAction::Rest, Kind::Rest)
            | (UafAction::Outing, Kind::Outing { .. } | Kind::OutingWithSomeone)
            | (UafAction::Race, Kind::ObservedRace | Kind::RegisteredRace) => self.remaining == remaining,
            _ => false,
        }
    }

    fn gain(&self, played: &Kind, remaining: Option<u8>) -> Option<f64> {
        let mut matching = self.forecast.gains.iter()
            .filter(|(action, _)| self.applies(*action, played, remaining));
        let &(_, gain) = matching.next()?;
        matching.next().is_none().then_some(gain)
    }
}

/// An event can be the first page with the new date. It has no five stats.
/// Compare the previous previews when the complete numbers become visible.
#[derive(Debug)]
struct FollowTraining {
    slot: u8,
    before: [Option<u16>; 5],
    gains: [[Option<u16>; 5]; 5],
    colours: [Option<UafSportColor>; 5],
    totals: [Option<u16>; 3],
}

impl FollowTraining {
    fn confirmed(&self, next: &UafTurnInput) -> bool {
        let Some(colour) = self.colours[usize::from(self.slot)] else { return false };
        let i = colour.index();
        if !self.totals[i].zip(next.state.color_totals[i]).is_some_and(|(before, now)| now > before) {
            return false;
        }
        // An event may add more stats. Do not attribute the choice when another
        // linked training could also account for the change, or a preview is missing.
        let mut fits = (0..5).filter(|&s| {
            self.colours[s] == Some(colour) && (0..5).all(|j| {
                self.before[j].zip(next.stats_disp[j]).zip(self.gains[s][j])
                    .is_none_or(|((old, now), gain)| old.saturating_add(gain) <= now)
            })
        });
        self.gains[usize::from(self.slot)].iter().all(Option::is_some)
            && self.before.iter().all(Option::is_some) && next.stats_disp.iter().all(Option::is_some)
            && fits.next() == Some(usize::from(self.slot)) && fits.next().is_none()
    }
}

#[derive(Debug, Default)]
pub(crate) struct Luck {
    // Never checkpoint a prediction, a transaction or a suggested action.
    board: Option<Board>,
    confirmed: Option<(u16, u8)>,
    uncertain: bool,
    delayed: Option<FollowTraining>,
    fraction: f64,
}

impl Luck {
    pub(crate) fn training_receipt(&mut self, turn_slot: (u16, u8), applied: bool) {
        if self.board.as_ref().is_some_and(|b| b.turn == turn_slot.0) {
            self.confirmed = applied.then_some(turn_slot);
        }
    }

    /// Following observes the result. Merely being the first plausible way to
    /// explain the level totals is not sufficient to identify a training.
    pub(crate) fn manual(
        &mut self, turn: u16, action: Option<&Kind>, pending: Option<u8>,
        bundle: &crate::vision_career::VisionTurnBundle, history: &VisionUafHistory,
    ) {
        self.uncertain = action.is_none();
        self.delayed = pending.map(|slot| FollowTraining {
            slot, before: bundle.stats,
            gains: bundle.tiles.each_ref().map(|d| d.as_ref().map_or([None; 5], |d| d.stat_gains)),
            colours: history.training_colors, totals: history.color_totals,
        });
        if let Some(Kind::Train { slot, .. }) = action {
            self.training_receipt((turn, *slot), true);
        }
    }

    pub(crate) fn advance(&mut self, prev: u16, turn: u16, history: &VisionUafHistory) {
        let Some(board) = self.board.as_mut() else { return };
        let uncertain = std::mem::take(&mut self.uncertain);
        let played = history.pending_action.as_ref().filter(|p| p.turn1 == prev).map(|p| &p.kind);
        if turn != prev + 1 || prev < board.turn {
            self.board = None;
        } else if prev == board.turn {
            board.gain = played.filter(|_| !uncertain || self.delayed.is_some()).and_then(|k| board.gain(k, history.consultations_remaining));
            board.training = match played { Some(Kind::Train { slot, .. }) => Some(*slot), _ => None };
        } else if !board.races[usize::from(prev - 1)]
            || played.is_some_and(|k| !matches!(k, Kind::ObservedRace | Kind::RegisteredRace))
        {
            // Scheduled races between decisions are already part of the forecast.
            self.board = None;
        }
    }

    fn change(&self, next: &Board) -> Option<f64> {
        let prev = self.board.as_ref()?;
        if prev.objective != next.objective
            || prev.training.is_some_and(|s| self.confirmed != Some((prev.turn, s)))
        {
            return None;
        }
        let spent = next.spent.checked_sub(prev.spent)?;
        // An unobserved manual purchase would otherwise look like bad luck.
        if next.skill_pt?.checked_add(spent)? < prev.skill_pt? { return None; }
        Some(next.forecast.baseline - prev.forecast.baseline - prev.gain? + f64::from(spent) * POINT_VALUE)
    }

    pub(crate) fn observe(&mut self, log: &mut CareerLog, input: &UafTurnInput, hash: &str, decision: &UafDecision) {
        let Some(forecast) = &decision.forecast else { return };
        let turn = input.turn;
        if let Some(prev) = &self.board && prev.turn == turn && prev.objective == hash {
            // The first forecast includes all the possible swaps. Reading the new
            // colours is part of the same choice, never a second roll of luck.
            return;
        }
        if let Some(pending) = self.delayed.take()
            && let Some(prev) = &self.board
            && prev.turn + 1 == turn && pending.confirmed(input)
        {
            self.confirmed = Some((prev.turn, pending.slot));
        }
        let next = Board {
            turn, objective: hash.into(), forecast: forecast.clone(), colours: input.state.training_colors,
            remaining: input.state.consultations_remaining,
            races: input.schedule.as_ref().map_or(input.is_racing_turn, |s| s.slot_type.map(|slot| matches!(slot, 1 | 2))),
            skill_pt: input.skill_pt, spent: log.spent(), gain: None, training: None,
        };
        if log.luck.last().is_none_or(|point| point.turn < turn) {
            let delta = self.change(&next);
            let score = log.luck.last().map_or(0., |p| f64::from(p.total)) + self.fraction + delta.unwrap_or_default();
            self.fraction = score - score.round();
            log.luck.push(LuckPoint { turn, total: score.round() as i32, joined: delta.is_some() });
        }
        self.board = Some(next);
        self.confirmed = None;
        self.uncertain = false;
    }
}
