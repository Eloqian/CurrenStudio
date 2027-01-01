//! When the sport overview has to be opened again.
use super::*;

/// A row must still be able to reach its printed sum with the missing cells in 1..=100.
fn fits(row: &[Option<u8>], total: u16) -> bool {
    let read: u16 = row.iter().flatten().map(|&n| u16::from(n)).sum();
    let missing = row.iter().filter(|v| v.is_none()).count() as u16;
    (read + missing..=read + 100 * missing).contains(&total)
}

impl TurnEvidence {
    /// The overview opens under a flash. Reject contradictions before the
    /// totals can affect outings, heat charges, or the tournament record.
    pub(crate) fn read_overview(&mut self, page: &uma_vision::UafSportOverviewObservation) -> [Option<u16>; 3] {
        let mut shown = page.color_totals;
        for (c, (seen, row)) in self.overview.as_chunks_mut::<5>().0.iter_mut()
            .zip(page.sport_levels.as_chunks::<5>().0).enumerate()
        {
            let total = shown[c].or(self.totals[c]);
            if row.iter().flatten().any(|n| !(1..=100).contains(n)) || total.is_some_and(|v| !fits(row, v)) {
                shown[c] = None;
                continue;
            }
            // A wrong digit from an older frame could otherwise be offset by
            // the last hidden cell and turn a win into a loss.
            let conflict = row.iter().zip(&*seen).any(|(&a, &b)| crate::vision_assemble::differs(a, b))
                || crate::vision_assemble::differs(shown[c], self.totals[c]);
            let merged = std::array::from_fn(|i| row[i].or(seen[i]));
            *seen = if conflict || total.is_some_and(|v| !fits(&merged, v)) { *row } else { merged };
        }
        shown
    }
}

impl VisionUafHistory {
    /// One missing level follows from the total and four visible levels.
    /// Several need a matching record. A sport cannot lose levels.
    pub(crate) fn fill_levels(&self, mut levels: [Option<u8>; 15], totals: [Option<u16>; 3]) -> [Option<u8>; 15] {
        for (c, ((row, known), total)) in levels.as_chunks_mut::<5>().0.iter_mut()
            .zip(self.sport_levels.as_chunks::<5>().0).zip(totals).enumerate()
        {
            let Some(total) = total else { continue };
            let mut gaps = row.iter().enumerate().filter_map(|(i, v)| v.is_none().then_some(i));
            let Some(i) = gaps.next() else { continue };
            if row.iter().zip(known).any(|(v, old)| v.zip(*old).is_some_and(|(v, old)| v < old)) {
                continue;
            }
            if gaps.next().is_none() {
                let read: u16 = row.iter().flatten().map(|&lv| u16::from(lv)).sum();
                row[i] = total.checked_sub(read).and_then(|lv| u8::try_from(lv).ok())
                    .filter(|&lv| (1..=100).contains(&lv) && known[i].is_none_or(|old| old <= lv));
            } else if row.iter().any(Option::is_some) && !self.sport_level_last_turn[c * 5..][..5].contains(&None)
                && row.iter().zip(known).all(|(seen, old)| seen.is_none() || seen == old)
                && !known.contains(&None) && fits(known, total)
            {
                *row = *known;
            }
        }
        levels
    }

    /// The last missing total may appear in the lobby or on a training.
    pub(crate) fn reconcile_levels(&mut self, turn: u16, evidence: &TurnEvidence) -> bool {
        if self.levels_settled(turn) || evidence.overview.iter().all(Option::is_none) {
            return self.confirm_levels(turn, evidence.totals);
        }
        let mut levels = self.fill_levels(evidence.overview, evidence.totals);
        for (row, total) in levels.as_chunks_mut::<5>().0.iter_mut().zip(evidence.totals) {
            if row.contains(&None) || total.is_none_or(|sum| !fits(row, sum)) {
                *row = [None; 5];
            }
        }
        let mut changed = self.apply_sport_levels(turn, levels, true);
        changed |= self.confirm_levels(turn, evidence.totals);
        changed
    }

    /// Levels carried into a turn count as read once all three totals on its page
    /// agree. No level ever falls, so equal totals also show that nothing rose in a turn
    /// nobody watched. Two wrong levels can cancel out in a sum, so a record that a card
    /// has contradicted does not count. Anything else opens the overview.
    pub fn confirm_levels(&mut self, turn1: u16, totals: [Option<u16>; 3]) -> bool {
        if self.sport_level_last_turn.contains(&None)
            || (0..3).any(|c| totals[c].is_none() || totals[c] != self.exact_color_sum(c))
        {
            return false;
        }
        let settled = !self.levels_proved || self.results_pending(turn1);
        if settled {
            (self.levels_proved, self.level_drift_dirty) = (true, false);
            // They also settle a tournament of the turns before.
            self.apply_sport_levels(turn1, self.sport_levels, false);
        }
        self.level_drift_dirty = false;
        self.levels_confirmed_turn = Some(turn1);
        let counted = self.count_unseen_outings(turn1);
        let current = [Some(turn1); 15];
        std::mem::replace(&mut self.sport_level_last_turn, current) != current || settled || counted
    }

    pub(crate) fn results_pending(&self, turn1: u16) -> bool {
        self.comp_color_wins(turn1)[..uaf_completed_tournaments(turn1)].contains(&None) && !self.wins_lost(turn1)
    }

    pub fn needs_overview_peek(&self, turn1: u16) -> bool {
        if !(1..=78).contains(&turn1)
            || self.panel_peek_attempted_key == Some((turn1, self.consulted_steps_this_turn))
        {
            return false;
        }
        self.sport_levels.iter().any(Option::is_none)
            || self.level_drift_dirty || self.results_pending(turn1)
            || self.sport_level_last_turn.iter().any(|t| *t != Some(turn1))
    }

    pub fn mark_peek_attempted(&mut self, turn1: u16) {
        self.panel_peek_attempted_key = Some((turn1, self.consulted_steps_this_turn));
    }
}

#[cfg(test)]
#[path = "vision_uaf_confirm_tests.rs"]
mod tests;
