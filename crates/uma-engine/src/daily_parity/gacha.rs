use crate::daily_flow::{DailyChoice, DailyFrame, RESEND_MS, Step, tap, wait};
use crate::flow::Point;
use uma_core::{ActionIntent, DEFAULT_FREE_GACHA_MAX_SCANS};

#[derive(Debug, Clone, Copy, Default)]
pub struct FreeGachaScanObs {
    pub free_button: Option<Point>,
    pub confirm_dialog_open: bool,
    pub confirm_says_free: bool,
    pub confirm_currency_cost: Option<u32>,
    pub confirm_ticket_cost: Option<u32>,
    pub voucher_or_paid: bool,
    pub confirm_button: Option<Point>,
    pub next_banner_button: Option<Point>,
    pub banner_sig: Option<u64>,
    pub draw_count: Option<u8>,
    pub frame_id: u64,
    pub result: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecruitEvidence {
    /// A dialog that itself states the draw is free. The point starts it.
    Confirm,
    /// The next page of a draw. Its film can also be another one, the result cannot.
    Advance(u8),
}

/// The page of a draw that names its result.
const RESULT_PAGE: u8 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FreeGachaOutcome {
    Act(ActionIntent),
    NotFoundOrRetryLater,
    /// Every banner was read and none has a free draw left today.
    NoneLeft,
    Claimed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Draw {
    banner: u64,
    count: u8,
}

#[derive(Debug, Clone, Copy, Default)]
enum Phase {
    #[default]
    Search,
    Switching(u64),
    Opening(Draw, u64),
    Confirmed(Draw, u64),
    /// Started from a dialog that proved itself free, or found on its result page.
    Drawing,
}

#[derive(Debug, Clone)]
pub struct FreeGachaScanner {
    limit: u8,
    pages: Vec<u64>,
    phase: Phase,
    proposal: Option<Phase>,
    since: Option<u64>,
    advanced: Option<(u8, u64)>,
    turned: usize,
}

impl Default for FreeGachaScanner {
    fn default() -> Self {
        Self::new(DEFAULT_FREE_GACHA_MAX_SCANS)
    }
}

impl FreeGachaScanner {
    pub fn new(limit: u8) -> Self {
        Self {
            limit: limit.clamp(1, 50),
            pages: Vec::new(),
            phase: Phase::Search,
            proposal: None,
            since: None,
            advanced: None,
            turned: 0,
        }
    }

    pub fn scans(&self) -> u8 {
        self.pages.len() as u8
    }
    pub fn reset(&mut self) {
        *self = Self::new(self.limit);
    }

    pub(crate) fn revoke(&mut self) {
        self.proposal = None;
        if !self.pending_result() {
            self.reset();
        }
    }

    pub fn dispatched(&mut self) {
        if let Some(next) = self.proposal.take() {
            self.phase = next;
        }
    }

    pub(crate) fn pending_result(&self) -> bool {
        matches!(self.phase, Phase::Confirmed(..) | Phase::Drawing)
    }

    pub(crate) fn coverage(&self) -> usize {
        self.pages.len() + self.turned
    }

    /// Pages of a draw and films, or `None` while banners are still being searched.
    fn recruit(&mut self, ctx: &DailyFrame<'_>) -> Option<Step> {
        self.proposal = None;
        for &(choice, p) in ctx.choices {
            match (choice, self.phase) {
                (DailyChoice::Recruit(RecruitEvidence::Confirm), Phase::Search | Phase::Opening(..)) => {
                    self.proposal = Some(Phase::Drawing);
                    return Some(Step::Act(tap(p, "confirm free draw")));
                }
                (DailyChoice::Recruit(RecruitEvidence::Advance(page)), _) => {
                    if page == RESULT_PAGE {
                        self.phase = Phase::Drawing;
                    }
                    match self.advanced {
                        Some((seen, at)) if seen == page && ctx.now_ms.saturating_sub(at) < RESEND_MS => {
                            return Some(Step::Act(wait("await next draw page")));
                        }
                        Some((seen, _)) if seen == page => {}
                        _ => self.turned += 1,
                    }
                    self.advanced = Some((page, ctx.now_ms));
                    return Some(Step::Act(tap(p, "advance free draw")));
                }
                // Back on the banners with the free button gone.
                (DailyChoice::Banner { count: None, .. }, Phase::Drawing) => return Some(Step::Complete),
                _ => {}
            }
        }
        matches!(self.phase, Phase::Drawing).then(|| Step::Act(wait("await free draw result")))
    }

    pub fn step(&mut self, o: &FreeGachaScanObs) -> FreeGachaOutcome {
        use FreeGachaOutcome::{Act, Claimed, NoneLeft, NotFoundOrRetryLater};
        self.proposal = None;
        let draw = o
            .banner_sig
            .zip(o.draw_count)
            .and_then(|(banner, count)| matches!(count, 1 | 10).then_some(Draw { banner, count }));
        if let Phase::Confirmed(owned, frame) = self.phase {
            if o.result && !o.confirm_dialog_open && o.frame_id > frame && draw == Some(owned) {
                self.reset();
                return Claimed;
            }
            return Act(wait("await owned free draw result"));
        }
        if o.result {
            return Act(wait("unowned draw result"));
        }
        if o.confirm_dialog_open {
            if let Phase::Opening(owned, frame) = self.phase
                && o.frame_id > frame
                && draw == Some(owned)
                && o.confirm_says_free
                && !o.voucher_or_paid
                && o.confirm_currency_cost == Some(0)
                && o.confirm_ticket_cost == Some(0)
            {
                let Some(p) = o.confirm_button else {
                    return Act(wait("await verified draw confirmation"));
                };
                self.proposal = Some(Phase::Confirmed(owned, o.frame_id));
                return Act(tap(p, "confirm free draw"));
            }
            return Act(ActionIntent::Stop {
                reason: "unverified free draw identity or debit".into(),
            });
        }
        let Some(sig) = o.banner_sig else {
            return Act(wait("await settled banner identity"));
        };
        match self.phase {
            Phase::Opening(_, _) => return Act(wait("await draw confirmation")),
            Phase::Switching(last) if last == sig => return Act(wait("await banner change")),
            _ => {}
        }
        if o.next_banner_button.is_none() && o.free_button.is_none() {
            return Act(wait("await calibrated banner controls"));
        }
        if self.pages.last() != Some(&sig) {
            if self.pages.first() == Some(&sig) {
                return NoneLeft;
            }
            if self.pages.contains(&sig) || self.scans() >= self.limit {
                return NotFoundOrRetryLater;
            }
            self.pages.push(sig);
        }
        if !o.voucher_or_paid
            && let Some(p) = o.free_button
        {
            let Some(owned) = draw else {
                return Act(wait("await draw count"));
            };
            self.proposal = Some(Phase::Opening(owned, o.frame_id));
            return Act(tap(p, "open free draw"));
        }
        let Some(p) = o.next_banner_button else {
            return Act(wait("await calibrated carousel control"));
        };
        self.proposal = Some(Phase::Switching(sig));
        Act(tap(p, "scan next banner"))
    }

    pub(crate) fn observe(&mut self, ctx: &DailyFrame<'_>) -> Step {
        if let Some(step) = self.recruit(ctx) {
            return step;
        }
        let mut g = ctx.parity.free_gacha.unwrap_or_default();
        // The legacy OCR arrow is not a calibrated control. Use only the bound carousel target.
        if g.banner_sig.is_none() {
            g.next_banner_button = None;
        }
        for &(choice, p) in ctx.choices {
            match choice {
                DailyChoice::Banner {
                    signature,
                    frame,
                    count,
                    zero_tickets,
                } => {
                    g.banner_sig = Some(signature);
                    g.frame_id = frame;
                    g.draw_count = count;
                    g.confirm_ticket_cost = zero_tickets.then_some(0);
                }
                DailyChoice::NextBanner => g.next_banner_button = Some(p),
                _ => {}
            }
        }
        g.result = ctx.obs.scene == uma_core::SceneId::GachaResult;
        g.voucher_or_paid |= ctx.obs.paid_retry_required;
        let expired = ctx
            .now_ms
            .saturating_sub(*self.since.get_or_insert(ctx.now_ms))
            >= 60_000;
        if expired && !self.pending_result() {
            return Step::Defer("banner search elapsed");
        }
        match self.step(&g) {
            FreeGachaOutcome::Act(ActionIntent::Stop { .. }) => {
                Step::Pause("unverified free draw identity or debit")
            }
            FreeGachaOutcome::Act(a) => Step::Act(a),
            FreeGachaOutcome::Claimed => Step::Complete,
            FreeGachaOutcome::NoneLeft => Step::Exhausted,
            FreeGachaOutcome::NotFoundOrRetryLater => Step::Defer("free draw cycle or scan cap"),
        }
    }
}
