use super::PresentsMissionsTracker;
use crate::daily_flow::{DailyChoice, DailyFrame, Step, tap, wait};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimTab {
    Gifts,
    Daily,
    Main,
    Limited,
    Title,
    Pass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimOutcome {
    Empty,
    Claimed,
    Partial,
    FullInventory,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollectionEvidence {
    CloseGifts,
    MissionStrip { limited: bool },
    Open(ClaimTab),
    Claim(ClaimTab),
    Outcome(ClaimTab, ClaimOutcome),
}

const TABS: [ClaimTab; 6] = [
    ClaimTab::Gifts,
    ClaimTab::Daily,
    ClaimTab::Main,
    ClaimTab::Limited,
    ClaimTab::Title,
    ClaimTab::Pass,
];

#[derive(Debug, Clone)]
pub struct CollectionState {
    pub(crate) tracker: PresentsMissionsTracker,
    outcomes: [Option<ClaimOutcome>; 6],
    proposed: Option<CollectionEvidence>,
    opening: Option<ClaimTab>,
    awaiting: Option<ClaimTab>,
}

impl CollectionState {
    pub(crate) fn new(tracker: PresentsMissionsTracker) -> Self {
        Self {
            tracker,
            outcomes: [None; 6],
            proposed: None,
            opening: None,
            awaiting: None,
        }
    }

    pub fn outcome(&self, tab: ClaimTab) -> Option<ClaimOutcome> {
        self.outcomes[tab as usize]
    }

    fn enabled(&self, tab: ClaimTab) -> bool {
        if tab == ClaimTab::Gifts {
            self.tracker.want_presents
        } else {
            self.tracker.want_missions
        }
    }

    pub(crate) fn pending_result(&self) -> bool {
        self.awaiting.is_some()
    }

    pub(crate) fn revoke(&mut self) {
        self.proposed = None;
        self.opening = None;
    }

    pub(crate) fn coverage(&self) -> usize {
        self.outcomes.iter().flatten().count()
    }

    pub(crate) fn dispatched(&mut self) {
        match self.proposed.take() {
            Some(CollectionEvidence::Claim(tab)) => self.awaiting = Some(tab),
            Some(CollectionEvidence::Open(tab)) => self.opening = Some(tab),
            _ => {}
        }
    }

    pub(crate) fn step(&mut self, ctx: &DailyFrame<'_>) -> Step {
        use ClaimOutcome::*;
        use CollectionEvidence::*;
        self.proposed = None;
        let mut claim = None;
        let mut close_gifts = None;
        let mut strip = None;
        for &(choice, p) in ctx.choices {
            match choice {
                DailyChoice::Collection(CloseGifts) => close_gifts = Some(p),
                DailyChoice::Collection(MissionStrip { limited }) => strip = Some(limited),
                DailyChoice::Collection(Outcome(tab, status)) if self.enabled(tab) => {
                    if status != Empty && self.awaiting != Some(tab) {
                        continue;
                    }
                    self.outcomes[tab as usize].get_or_insert(status);
                    if self.awaiting == Some(tab) {
                        self.awaiting = None;
                    }
                }
                DailyChoice::Collection(Claim(tab)) => {
                    if claim.is_some() {
                        return Step::Act(wait("ambiguous collection tab"));
                    }
                    claim = Some((tab, p));
                }
                _ => {}
            }
        }
        // A legacy mission marker does not identify any optional event tabs.
        for tab in TABS {
            let empty = if tab == ClaimTab::Gifts {
                ctx.parity.presents_claimed
            } else {
                tab == ClaimTab::Daily && ctx.parity.missions_claimed
            };
            if self.enabled(tab) && empty && self.outcome(tab).is_none() {
                self.outcomes[tab as usize] = Some(if self.awaiting == Some(tab) {
                    Claimed
                } else {
                    Empty
                });
                if self.awaiting == Some(tab) {
                    self.awaiting = None;
                }
            }
        }
        if self.awaiting.is_some() {
            return Step::Act(wait("await claim outcome"));
        }
        if let Some(tab) = self.opening {
            if self.outcome(tab).is_none() && !claim.is_some_and(|(seen, _)| seen == tab) {
                return Step::Act(wait("await selected collection tab"));
            }
            self.opening = None;
        }
        let done = |t| matches!(self.outcome(t), Some(Claimed | Empty));
        let gifts = done(ClaimTab::Gifts);
        let missions = TABS[1..].iter().copied().all(|t| {
            done(t)
                || t == ClaimTab::Pass && strip.is_some()
                || t == ClaimTab::Limited && strip == Some(false)
        });
        if gifts {
            self.tracker.record_presents_claimed()
        }
        if missions {
            self.tracker.record_missions_claimed()
        }
        if self.tracker.is_complete() {
            return Step::Complete;
        }
        if self.tracker.presents_done
            && let Some(close) = close_gifts
        {
            return Step::Navigate(close, "close verified gift box");
        }
        let unread = |t| self.enabled(t) && self.outcome(t).is_none();
        if let Some((tab, p)) = claim
            && unread(tab)
        {
            self.proposed = Some(Claim(tab));
            return Step::Act(tap(p, "claim enabled collection tab"));
        }
        for &(choice, p) in ctx.choices {
            if let DailyChoice::Collection(Open(tab)) = choice
                && unread(tab)
            {
                self.proposed = Some(Open(tab));
                return Step::Act(tap(p, "open unread collection tab"));
            }
        }
        if ctx.choices.is_empty() || close_gifts.is_some() || strip.is_some() {
            return Step::Act(wait("await readable collection controls"));
        }
        for tab in TABS {
            if self.enabled(tab) && self.outcome(tab).is_none() {
                self.outcomes[tab as usize] = Some(Unavailable);
            }
        }
        Step::Unavailable("unfinished or unavailable collection tabs")
    }
}
