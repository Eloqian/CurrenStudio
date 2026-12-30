//! Compare consecutive forecasts only after identifying what the player actually did.
//! No choice, resource approval or retry reads this state.
use super::{CareerLog, LuckGap as Gap, LuckPoint};
use crate::vision_career::VisionTurnBundle;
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
    points: SkillPoints,
    spent: u32,
    gain: Result<f64, Gap>,
    proof: Proof,
    forced_race: Option<u16>,
    training: Option<u8>,
    previews: Previews,
    result: Reading,
}

/// A high misread must not turn the next correct balance into an apparent purchase.
/// Count confirmed spending back in before comparing any two readings.
#[derive(Debug)]
struct SkillPoints {
    balance: Option<u64>,
    last: Option<(u16, u64)>,
}

impl SkillPoints {
    fn read(&mut self, turn: u16, points: u32, spent: u32) {
        let now = u64::from(points) + u64::from(spent);
        if self.last.replace((turn, now)) == Some((turn, now)) {
            self.balance = self.balance.filter(|&old| now >= old).map(|_| now);
        }
    }

    fn finish_turn(&mut self, turn: u16) {
        // A final reading below the old balance is unresolved. A reward
        // on another date cannot clear it.
        if let Some((seen, now)) = self.last && seen == turn {
            self.balance = self.balance.filter(|&old| now >= old);
        }
    }
}

/// The displayed gains that went into the forecast, before the training flashed.
#[derive(Debug)]
struct Previews {
    stats: [Option<u16>; 5],
    levels: [Option<u8>; 5],
    gains: [Option<[u16; 5]>; 5],
}

impl Previews {
    fn of(input: &UafTurnInput) -> Self {
        Self {
            stats: input.stats_disp,
            levels: input.tiles.map(|t| t?.level_gain),
            gains: input.tiles.map(|t| complete(t?.stat_gains.map(|n| u16::try_from(n).ok()))),
        }
    }
}

/// Printed numbers from the immediately following date. Effects can obscure
/// different fields in successive pictures.
#[derive(Debug, Default)]
struct Reading {
    stats: [Option<u16>; 5],
    totals: [Option<u16>; 3],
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

    fn record(&mut self, played: Option<&Kind>, remaining: Option<u8>) {
        self.gain = played.ok_or(Gap::ActionUnknown)
            .and_then(|k| self.gain(k, remaining).ok_or(Gap::ActionNotEvaluated));
        self.training = match played { Some(Kind::Train { slot, .. }) => Some(*slot), _ => None };
    }
}

/// Evidence belongs to the *original* decision, including while a race owns the next day.
#[derive(Debug)]
enum Proof {
    Automatic(Option<u8>),
    Seen,
    Missing(Gap),
    Training(Training),
    Levels([u16; 3]),
}

#[derive(Debug)]
struct Training {
    slot: usize,
    totals: [u16; 3],
    before: [Option<u16>; 5],
    caps: [Option<u16>; 5],
    linked: Vec<(usize, [u16; 5])>,
}

fn complete<const N: usize>(a: [Option<u16>; N]) -> Option<[u16; N]> {
    (!a.contains(&None)).then(|| a.map(Option::unwrap))
}

impl Training {
    fn read(
        b: &VisionTurnBundle, h: &VisionUafHistory, slot: usize, colours: [Option<UafSportColor>; 5],
        levels: [Option<u8>; 5], board: &Board, alone: bool,
    ) -> Result<Self, Gap> {
        let colour = colours[slot].ok_or(Gap::PreviewMissing)?;
        let mut totals = complete(h.color_totals).ok_or(Gap::ResultUnread)?;
        let i = colour.index();
        let mut linked = Vec::new();
        for (s, c) in colours.iter().enumerate() {
            if c.ok_or(Gap::PreviewMissing)? != colour { continue; }
            let gain = levels[s].ok_or(Gap::PreviewMissing)?;
            let old = h.sport_levels[5 * i + s].ok_or(Gap::ResultUnread)?;
            totals[i] += u16::from(gain.min(100u8.saturating_sub(old)));
        }
        if Some(totals[i]) == h.color_totals[i] { return Err(Gap::ActionUnknown); }
        // At the level cap, an outing can also raise just one colour.
        if !alone && h.came_along(totals.map(Some)) != Some(false) { return Err(Gap::ActionUnknown); }
        // A single sport of this colour needs no attribute preview. Otherwise
        // an unread competitor is still possible, especially after a swap.
        if colours.iter().filter(|&&c| c == Some(colour)).count() > 1 {
            let same = board.remaining.is_some() && board.remaining == h.consultations_remaining
                && board.colours == colours && !levels.contains(&None)
                && board.previews.levels == levels && board.previews.stats == b.stats;
            for (s, c) in colours.iter().enumerate() {
                if *c != Some(colour) { continue; }
                let saved = board.previews.gains[s].filter(|_| same);
                let latest = b.tiles[s].as_ref().and_then(|tile| complete(tile.stat_gains));
                if saved.zip(latest).is_some_and(|(a, b)| a != b) { return Err(Gap::ResultConflict); }
                linked.push((s, latest.or(saved).ok_or(Gap::PreviewMissing)?));
            }
        }
        Ok(Self { slot, totals, before: b.stats, caps: b.caps, linked })
    }

    fn verify(&self, totals: [u16; 3], stats: [Option<u16>; 5]) -> Result<(), Gap> {
        if self.totals != totals { return Err(Gap::ResultConflict); }
        if self.linked.is_empty() { return Ok(()); }
        let before = complete(self.before).ok_or(Gap::ResultUnread)?;
        let now = complete(stats).ok_or(Gap::ResultUnread)?;
        // An event can add stats. A decrease invalidates lower bounds, and a
        // capped stat can never exclude another training that would also hit it.
        if (0..5).any(|i| now[i] < before[i]) { return Err(Gap::ResultConflict); }
        // Without a personal cap, only a stat below the scenario's minimum
        // possible cap can rule out an alternative.
        let may_be_capped = |i: usize| self.caps[i].map_or_else(
            || uma_brain::to_internal_u32(now[i]) >= uma_brain::uaf_input::UAF_BASIC_STATUS_LIMIT_INTERNAL[i] as u32,
            |cap| now[i] >= cap,
        );
        let mut fits = self.linked.iter().filter(|(_, gain)| (0..5).all(|i| {
            now[i] >= before[i].saturating_add(gain[i]) || may_be_capped(i)
        }));
        let Some((slot, gain)) = fits.next() else { return Err(Gap::ResultConflict) };
        if fits.next().is_some() { return Err(Gap::LinkedTrainings); }
        if *slot != self.slot || (0..5).any(|i| {
            now[i] < before[i].saturating_add(gain[i]) && self.caps[i] != Some(now[i])
        }) {
            return Err(Gap::ResultConflict);
        }
        Ok(())
    }
}

impl Proof {
    fn follow(
        board: &Board, b: &VisionTurnBundle, history: &VisionUafHistory, action: Option<&Kind>, failed: bool, alone: bool,
    ) -> Self {
        match action {
            Some(Kind::Train { slot, training_colors, level_gains, .. }) if !failed => {
                Training::read(b, history, usize::from(*slot), *training_colors, *level_gains, board, alone)
                    .map_or_else(Self::Missing, Self::Training)
            }
            Some(Kind::Rest) => complete(history.color_totals).map_or(Self::Missing(Gap::ResultUnread), Self::Levels),
            Some(Kind::Outing { is_friend: Some(true) }) => {
                let expected = std::array::from_fn(|c| history.total_after_outing(c));
                match complete(expected) {
                    Some(levels) if history.came_along(expected) == Some(true) => Self::Levels(levels),
                    _ => Self::Missing(Gap::ActionUnknown),
                }
            }
            None => Self::Missing(Gap::ActionUnknown),
            Some(_) => Self::Seen,
        }
    }

    fn check(&self, training: Option<u8>, result: &Reading) -> Result<(), Gap> {
        let totals = || complete(result.totals).ok_or(Gap::ResultUnread);
        match self {
            Self::Automatic(receipt) if training.is_some() && *receipt != training => Err(Gap::ResultUnread),
            Self::Automatic(_) | Self::Seen => Ok(()),
            Self::Missing(gap) => Err(*gap),
            Self::Training(t) => t.verify(totals()?, result.stats),
            Self::Levels(expected) => (totals()? == *expected).then_some(()).ok_or(Gap::ResultConflict),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Luck {
    // Open comparisons stay in memory. Only the displayed scores go into the log.
    board: Option<Board>,
    fraction: f64,
    // A manual purchase may precede the first search of the day. If the new
    // balance is unreadable, the input still values the points just spent.
    spent_at_reading: Option<(u16, u32, u32)>,
}

impl Luck {
    pub(crate) fn training_receipt(&mut self, (turn, slot): (u16, u8), applied: bool) {
        if let Some(board) = self.board.as_mut().filter(|b| b.turn == turn)
            && let Proof::Automatic(receipt) = &mut board.proof
        {
            *receipt = applied.then_some(slot);
        }
    }

    pub(crate) fn manual(
        &mut self, bundle: &VisionTurnBundle, history: &VisionUafHistory, action: Option<&Kind>, failed: bool, alone: bool,
    ) {
        if let Some(board) = self.board.as_mut().filter(|b| b.turn == bundle.turn) {
            // Keep the candidate and its own estimate together. Reconsidering
            // friend history on a later frame may replay the turn transition.
            board.record(action, history.consultations_remaining);
            board.proof = Proof::follow(board, bundle, history, action, failed, alone);
        }
    }

    /// A new date can appear on an event before a readable lobby. Only use
    /// a dated observation, not the levels projected from the guessed action.
    pub(crate) fn read_result(
        &mut self, turn: u16, hud: &uma_vision::VisionTurnObservation, totals: [Option<u16>; 3],
        forced: bool, log: &CareerLog,
    ) {
        let balance = hud.skill_pt.map(|pt| (turn, pt, log.spent()));
        if balance.is_some() { self.spent_at_reading = balance; }
        let Some(b) = self.board.as_mut().filter(|b| b.turn <= turn) else { return };
        if turn == b.turn + 1 {
            let r = &mut b.result;
            for (old, seen) in r.totals.iter_mut().zip(totals).chain(r.stats.iter_mut().zip(hud.five_status)) {
                *old = seen.or(*old);
            }
        }
        if forced { b.forced_race = Some(turn); }
        if let Some((_, points, spent)) = balance { b.points.read(turn, points, spent); }
    }

    pub(crate) fn advance(&mut self, prev: u16, turn: u16, history: &VisionUafHistory) {
        let Some(board) = self.board.as_mut() else { return };
        board.points.finish_turn(prev);
        let played = history.pending_action.as_ref().filter(|p| p.turn1 == prev).map(|p| &p.kind);
        if turn != prev + 1 || prev < board.turn {
            self.board = None;
        } else if prev == board.turn {
            if matches!(board.proof, Proof::Automatic(_)) {
                board.record(played, history.consultations_remaining);
            }
        } else if !board.races[usize::from(prev - 1)] || match played {
            None | Some(Kind::ObservedRace | Kind::RegisteredRace) => false,
            Some(Kind::Rest) => board.forced_race != Some(prev),
            _ => true,
        } {
            // Scheduled races between decisions are already part of the forecast.
            self.board = None;
        }
    }

    fn change(&self, next: &Board) -> Result<f64, Gap> {
        let prev = self.board.as_ref().ok_or(Gap::Interrupted)?;
        if prev.objective != next.objective { return Err(Gap::ObjectiveChanged); }
        let spent = next.spent.checked_sub(prev.spent).ok_or(Gap::SkillPoints)?;
        if next.points.balance.ok_or(Gap::SkillPoints)? < prev.points.balance.ok_or(Gap::SkillPoints)? {
            return Err(Gap::SkillPoints);
        }
        prev.proof.check(prev.training, &prev.result)?;
        Ok(next.forecast.baseline - prev.forecast.baseline - prev.gain? + f64::from(spent) * POINT_VALUE)
    }

    pub(crate) fn observe(&mut self, log: &mut CareerLog, input: &UafTurnInput, hash: &str, decision: &UafDecision) {
        let Some(forecast) = &decision.forecast else { return };
        let turn = input.turn;
        if let Some(prev) = &self.board && prev.turn == turn && prev.objective == hash {
            // The first forecast includes all the possible swaps. Reading the new
            // colours is part of the same choice, never a second roll of luck.
            return;
        }
        let spent = match self.spent_at_reading {
            Some((date, pt, spent)) if date == turn && input.skill_pt == Some(pt) => spent,
            _ => log.spent(),
        };
        let next = Board {
            turn, objective: hash.into(), forecast: forecast.clone(), colours: input.state.training_colors,
            remaining: input.state.consultations_remaining,
            races: input.schedule.as_ref().map_or(input.is_racing_turn, |s| s.slot_type.map(|slot| matches!(slot, 1 | 2))),
            points: SkillPoints { balance: input.skill_pt.map(|pt| u64::from(pt) + u64::from(spent)), last: None }, spent,
            previews: Previews::of(input), result: Reading::default(),
            gain: Err(Gap::ActionUnknown), training: None, forced_race: None, proof: Proof::Automatic(None),
        };
        if log.luck.last().is_none_or(|point| point.turn < turn) {
            // The forecast already reflects the new board, including the
            // player's choices. Only confirmed purchases need adding back.
            let projected_score = (forecast.baseline + f64::from(spent) * POINT_VALUE).round() as i32;
            let delta = self.change(&next);
            let gap = delta.err().filter(|_| !log.luck.is_empty());
            let score = log.luck.last().map_or(0., |p| f64::from(p.total)) + self.fraction + delta.unwrap_or_default();
            self.fraction = score - score.round();
            log.luck.push(LuckPoint {
                turn, projected_score: Some(projected_score), total: score.round() as i32, joined: delta.is_ok(), gap,
            });
        }
        self.board = Some(next);
    }
}
