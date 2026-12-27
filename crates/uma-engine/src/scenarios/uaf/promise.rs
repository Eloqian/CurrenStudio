//! A swap and its training are one choice. The model was trained to make them together, so
//! the training is kept after the swap as long as the game shows exactly the expected board.
use super::*;

#[derive(Debug, Clone)]
pub(super) struct Promise {
    run_id: String,
    turn1: u16,
    slot: u8,
    /// Swaps of this turn, the count and the cards when the choice was made.
    made: u8,
    remaining: u8,
    board: [UafSportColor; 5],
    steps: &'static [(UafSportColor, UafSportColor)],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Promised {
    pub slot: usize,
    pub swaps_left: bool,
}

impl VisionUafConsultController {
    /// The training chosen together with the swaps that have just been planned.
    pub(crate) fn promise(&mut self, slot: u8, kind: UafConsultationKind, made: u8) {
        self.promise = self.active.as_ref().map(|step| Promise {
            run_id: step.run_id.clone(),
            turn1: step.turn1,
            slot,
            made,
            remaining: step.origin_rem,
            board: step.pre_swap_colors,
            steps: kind.atomic_steps(),
        });
    }

    /// What is left of the choice after its first swap. `None` as soon as anything differs.
    pub(crate) fn promised(
        &self, run_id: &str, turn1: u16, board: [Option<UafSportColor>; 5], remaining: Option<u8>, swaps: u8,
    ) -> Option<Promised> {
        let p = self.promise.as_ref().filter(|p| p.run_id == run_id && p.turn1 == turn1)?;
        let done = swaps.checked_sub(p.made).filter(|&n| n > 0)?;
        let (gone, left) = p.steps.split_at_checked(usize::from(done))?;
        let expected = gone.iter().fold(p.board, |b, &(from, to)| apply_swap(b, from, to));
        (expected.map(Some) == board && remaining.is_some() && remaining == p.remaining.checked_sub(done)
            && left.is_empty() != self.has_pending())
        .then(|| Promised { slot: usize::from(p.slot), swaps_left: !left.is_empty() })
    }
}
