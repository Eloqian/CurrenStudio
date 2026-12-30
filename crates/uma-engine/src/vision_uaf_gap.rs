//! Turns that nobody saw: what they leave unsure about the scenario friend, and how the sport
//! levels settle it.
use super::VisionUafHistory;
use super::action::BASE_GAIN;

/// Why her progress stopped being certain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FriendLostCause {
    /// The player went on while the program was paused or closed.
    TurnsNotSeen,
    /// Somebody came along on an outing and the name was not read.
    CompanionUnread,
    /// A partner of the training that was carried out has no name.
    PartnerUnread,
    /// She stood on a training that failed.
    TrainingFailed,
}

/// The first turn that left her progress unsure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FriendLost {
    pub turn: u16,
    pub cause: FriendLostCause,
}

/// What was certain when such turns began.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct OutingGap {
    since: u16,
    used: u8,
    levels: [u8; 15],
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct FriendDoubt {
    /// She has been met, whatever else is unsure.
    pub met: bool,
    /// The turn before is taken for an outing with her.
    pub with_her: bool,
    /// Her bond before turns that nobody saw. It stands in until she is seen again, but it does not
    /// show how far she is by now.
    pub bond: Option<u8>,
    pub gap: Option<OutingGap>,
    pub lost: Option<FriendLost>,
}

impl FriendDoubt {
    pub(super) fn valid(&self, turn1: u16) -> bool {
        self.bond.is_none_or(|bond| bond <= 100) && self.gap.as_ref().is_none_or(|gap| {
            (1..turn1).contains(&gap.since) && gap.used < 5 && gap.levels.iter().all(|lv| (1..=100).contains(lv))
        })
    }
}

impl OutingGap {
    /// An outing with her raises all sports by one. A training raises sports of one colour, each
    /// by three or more. Nothing else raises any, and none rises above 100. Several numbers of
    /// outings can fit, and then none of them is taken.
    fn outings(&self, turn1: u16, now: &[u8; 15]) -> Option<u8> {
        let days = turn1.checked_sub(self.since)?;
        let free = (self.since..turn1).filter(|&day| !uma_core::uaf_is_summer_camp(day)).count();
        let fits = |went: &u8| {
            let mut trained = [false; 3];
            for (sport, (&before, &now)) in self.levels.iter().zip(now).enumerate() {
                match now.checked_sub((before + went).min(100)) {
                    Some(0) => {}
                    Some(more) if more >= BASE_GAIN || now == 100 => trained[sport / 5] = true,
                    _ => return false,
                }
            }
            u16::from(*went) + trained.iter().filter(|&&t| t).count() as u16 <= days
        };
        let mut answers = (0..=5 - self.used).filter(|&n| usize::from(n) <= free).filter(fits);
        answers.next().filter(|_| answers.next().is_none())
    }
}

impl VisionUafHistory {
    /// The turns from `from` up to `to` can have changed her progress. What is certain by now stays:
    /// that she was met or can go out, and the count when none of them allowed an outing.
    pub(super) fn doubt_friend(&mut self, from: u16, to: u16, cause: FriendLostCause) {
        self.doubt.met |= self.friend_stage.is_some_and(|stage| stage > 0);
        let known = (self.friend_stage, self.friend_outings_used);
        self.friend_stage = self.friend_stage.filter(|&stage| stage == 2);
        if let Some(used) = self.friend_outings_used.filter(|&used| used < 5)
            && !(from..to).all(uma_core::uaf_is_summer_camp)
        {
            self.friend_outings_used = None;
            self.doubt.gap = self.known_levels().filter(|_| self.levels_proved && !self.level_drift_dirty)
                .map(|levels| OutingGap { since: from, used, levels });
        }
        if known != (self.friend_stage, self.friend_outings_used) {
            self.lost_friend(from, cause);
        }
    }

    /// The first loss counts until her progress is known again.
    pub(super) fn lost_friend(&mut self, turn: u16, cause: FriendLostCause) {
        self.doubt.lost.get_or_insert(FriendLost { turn, cause });
    }

    /// The next turn began before any total had confirmed the action of turn `from`. For her that
    /// is a turn nobody saw, and what `before` knew about her counts.
    pub(crate) fn take_back_friend(&mut self, mut before: Self, from: u16) {
        before.doubt_friend(from, from + 1, FriendLostCause::TurnsNotSeen);
        (self.friend_stage, self.friend_outings_used, self.doubt) = (before.friend_stage, before.friend_outings_used, before.doubt);
    }

    /// What a colour adds up to after an outing with her. Levels on record can be behind the total,
    /// and then none of them may have reached its limit in the meantime.
    pub(crate) fn total_after_outing(&self, color: usize) -> Option<u16> {
        let sum = self.exact_color_sum(color)?;
        let total = self.color_totals[color].or((!self.level_drift_dirty).then_some(sum))?;
        let behind = total.checked_sub(sum)?;
        self.sport_levels[color * 5..][..5].iter().flatten().try_fold(total, |total, &level| match u16::from(level) {
            100 => Some(total),
            level => (level + behind < 100).then_some(total + 1),
        })
    }

    /// Whether she came along on the turn that began with this history, from the totals of the next
    /// one. Each sport below 100 then rises by one, and a training raises only one colour. None
    /// while the totals fit both.
    pub(crate) fn came_along(&self, shown: [Option<u16>; 3]) -> Option<bool> {
        let mut rose = 0;
        for (color, now) in shown.into_iter().enumerate() {
            let Some(now) = now else { continue };
            let Some(before) = self.color_totals[color] else { continue };
            // So many sports were below 100, each at 1 to 99.
            let below = now.checked_sub(before).filter(|n| *n <= 5 && (500 - 99 * n..=500 - n).contains(&before));
            if below.is_none() || self.total_after_outing(color).is_some_and(|expected| expected != now) {
                return Some(false);
            }
            rose += u8::from(now > before);
        }
        (rose >= 2).then_some(true)
    }

    /// Every level of this turn is certain. Whether they tell the count.
    pub(super) fn count_unseen_outings(&mut self, turn1: u16) -> bool {
        let Some(gap) = self.doubt.gap.take().filter(|_| self.friend_outings_used.is_none()) else { return false };
        let went = self.known_levels().and_then(|levels| gap.outings(turn1, &levels));
        self.friend_outings_used = went.map(|went| gap.used + went);
        if went.is_some_and(|went| went > 0) {
            self.friend_stage = Some(2);
        }
        went.is_some()
    }

    fn known_levels(&self) -> Option<[u8; 15]> {
        self.sport_levels.iter().copied().collect::<Option<Vec<u8>>>()?.try_into().ok()
    }
}

#[cfg(test)]
#[path = "vision_uaf_gap_tests.rs"]
mod tests;
