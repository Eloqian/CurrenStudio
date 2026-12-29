//! When the sport overview has to be opened again.
use super::*;

impl VisionUafHistory {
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
        let settled = !self.levels_proved;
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

    pub fn needs_overview_peek(&self, turn1: u16) -> bool {
        if !(1..=78).contains(&turn1)
            || self.panel_peek_attempted_key == Some((turn1, self.consulted_steps_this_turn))
        {
            return false;
        }
        self.sport_levels.iter().any(Option::is_none)
            || self.level_drift_dirty
            || self.sport_level_last_turn.iter().any(|t| *t != Some(turn1))
    }

    pub fn mark_peek_attempted(&mut self, turn1: u16) {
        self.panel_peek_attempted_key = Some((turn1, self.consulted_steps_this_turn));
    }
}

#[cfg(test)]
#[path = "vision_uaf_confirm_tests.rs"]
mod tests;
