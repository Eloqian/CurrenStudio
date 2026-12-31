use super::{ClubRequestDecision, can_submit_club_request};
use crate::daily_flow::{DailyChoice, DailyFrame, Step, tap, wait};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClubEvidence {
    NoClub,
    Member {
        active_request: Option<bool>,
        cooldown_ms: Option<u64>,
    },
    Reward,
    Request(u8),
    /// A request that cannot be read, usually because its page is fading in.
    Unread,
    /// A request nothing was given to yet. The point opens the donation dialog.
    Offer {
        shoe: u8,
        recipient: u64,
    },
    /// The dialog of the offer opened before it. The game itself caps the pairs it gives.
    ConfirmOffer {
        shoe: u8,
        held: u32,
    },
    /// The way out of that dialog.
    CancelOffer,
    /// The notice that the confirmed pairs were given. The point closes it.
    Gave,
    /// Opens the dialog that asks the club for an item, or the open request if there is one.
    RequestMenu,
    /// Switch the request list from pennants to shoes. No request is posted.
    RequestShoesTab,
    /// A shoe in that dialog.
    RequestItem(u8),
    /// The dialog that posts the request for that shoe.
    ConfirmRequest(u8),
    Donation {
        shoe: u8,
        recipient: u64,
        stock: Option<u32>,
        quantity: u32,
        enabled: bool,
    },
    /// The open request, wherever the game shows it, with its shoe unless it is for something else.
    /// In CN the point closes its page.
    Requested(Option<u8>),
    /// The summary of a request that ran out. Closing it frees the menu for a new one.
    Ended,
    /// The notice that the last request is too recent for a new one. The point closes it.
    Refused,
    Donated {
        shoe: u8,
        recipient: u64,
    },
    End,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ClubState {
    proposed: Option<ClubEvidence>,
    awaiting: Option<ClubEvidence>,
    donated: Vec<(u8, u64)>,
    pub last_request_ms: Option<u64>,
    unread_since: Option<u64>,
    /// Sent by this run, not yet seen among the open requests.
    posted: Option<u8>,
    /// The game has a request from the last 8 hours, so none is sent.
    request_open: bool,
    /// Shoes of which no pair is left.
    used_up: Vec<u8>,
}

const UNREAD_MS: u64 = 5_000;

impl ClubState {
    pub fn dispatched(&mut self) {
        if let Some(action) = self.proposed.take() {
            self.awaiting = Some(action)
        }
    }

    pub(crate) fn revoke(&mut self) {
        self.proposed = None;
        self.unread_since = None;
        if !self.pending_result() {
            self.awaiting = None;
        }
    }

    pub fn pending_result(&self) -> bool {
        use ClubEvidence::*;
        self.posted.is_some()
            || self
                .awaiting
                .is_some_and(|e| !matches!(e, Offer { .. } | CancelOffer | Gave | RequestMenu | RequestShoesTab | RequestItem(_) | Requested(_) | Ended | Refused))
    }

    pub fn receipts(&self) -> usize {
        self.donated.len() + usize::from(self.last_request_ms.is_some())
    }

    pub fn step(&mut self, ctx: &DailyFrame<'_>) -> Step {
        use ClubEvidence::*;
        self.proposed = None;
        let evidence = || {
            ctx.choices.iter().filter_map(|&(c, p)| match c {
                DailyChoice::Club(e) => Some((e, p)),
                _ => None,
            })
        };
        if evidence().any(|(e, _)| e == NoClub) {
            return Step::Unavailable("no club membership");
        }
        if let Some((_, p)) = evidence().find(|(e, _)| *e == Reward) {
            return Step::Act(tap(p, "collect club reward"));
        }
        if let Some((ConfirmOffer { shoe, held }, p)) = evidence().find(|(e, _)| matches!(e, ConfirmOffer { .. })) {
            if self.awaiting == Some(CancelOffer) {
                return Step::Act(wait("await closed donation"));
            }
            let recipient = match self.awaiting {
                Some(Offer { shoe: opened, recipient }) if opened == shoe => recipient,
                // Left open by an earlier run.
                None if ctx.config.club_donate_shoe_types.contains(&shoe) => 0,
                _ => return Step::Act(wait("await matching club receipt")),
            };
            if held == 0 {
                let Some((cancel, p)) = evidence().find(|(e, _)| *e == CancelOffer) else {
                    return Step::Act(wait("await donation controls"));
                };
                // Every offer of this shoe opens the same empty dialog.
                self.used_up.push(shoe);
                self.proposed = Some(cancel);
                return Step::Act(tap(p, "close empty donation"));
            }
            self.proposed = Some(Donated { shoe, recipient });
            return Step::Act(tap(p, "donate shoes"));
        }
        if let Some((open @ Requested(shoe), p)) = evidence().find(|(e, _)| matches!(e, Requested(_)))
            && !matches!(self.awaiting, Some(Request(_)))
        {
            if matches!(self.awaiting, Some(Requested(_))) {
                return Step::Act(wait("await closed request page"));
            }
            if self.posted.take().is_some_and(|sent| shoe == Some(sent)) {
                self.last_request_ms = Some(ctx.now_ms);
            }
            self.request_open = true;
            self.proposed = Some(open);
            return Step::Act(tap(p, "close open request"));
        }
        if let Some((_, p)) = evidence().find(|(e, _)| *e == Ended) {
            if self.awaiting == Some(Ended) {
                return Step::Act(wait("await closed request page"));
            }
            self.proposed = Some(Ended);
            return Step::Act(tap(p, "close ended request"));
        }
        if let Some((_, p)) = evidence().find(|(e, _)| *e == Refused) {
            if self.awaiting == Some(Refused) {
                return Step::Act(wait("await closed request notice"));
            }
            // The game knows of a request from the last 8 hours. If this run sent one, that is it.
            if self.posted.take().is_some() {
                self.last_request_ms = Some(ctx.now_ms);
            }
            self.request_open = true;
            self.proposed = Some(Refused);
            return Step::Act(tap(p, "close request notice"));
        }
        // The game offers the list again only if the posted request did not arrive. That is not retried.
        if matches!(self.awaiting, None | Some(RequestMenu | RequestShoesTab))
            && self.posted.is_none()
            && ctx.config.club_request_shoes
            && let Some(shoe) = ctx.config.club_request_shoe_type
        {
            if self.awaiting != Some(RequestShoesTab)
                && let Some((_, p)) = evidence().find(|(e, _)| *e == RequestShoesTab)
            {
                self.proposed = Some(RequestShoesTab);
                return Step::Act(tap(p, "show requestable shoes"));
            }
            if let Some((item, p)) = evidence().find(|(e, _)| *e == RequestItem(shoe)) {
                self.proposed = Some(item);
                return Step::Act(tap(p, "choose requested shoe"));
            }
        }
        if let Some((ConfirmRequest(shoe), p)) = evidence().find(|(e, _)| matches!(e, ConfirmRequest(_)))
            && matches!(self.awaiting, None | Some(RequestItem(_)))
            && ctx.config.club_request_shoes
            && ctx.config.club_request_shoe_type == Some(shoe)
        {
            self.proposed = Some(Request(shoe));
            return Step::Act(tap(p, "post shoe request"));
        }
        if let Some((_, p)) = evidence().find(|(e, _)| *e == Gave) {
            if self.awaiting == Some(Gave) {
                return Step::Act(wait("await closed donation notice"));
            }
            if let Some(Donated { shoe, recipient }) = self.awaiting.take() {
                self.donated.push((shoe, recipient));
            }
            self.proposed = Some(Gave);
            return Step::Act(tap(p, "close donation notice"));
        }
        if let Some(Request(shoe)) = self.awaiting
            && let Some((menu, p)) = evidence().find(|(e, _)| *e == RequestMenu)
        {
            self.posted = Some(shoe);
            self.proposed = Some(menu);
            return Step::Act(tap(p, "check posted request"));
        }
        if matches!(self.awaiting, Some(CancelOffer | Gave | Requested(_) | Ended | Refused)) && evidence().any(|(e, _)| matches!(e, Member { .. })) {
            self.awaiting = None;
        }
        if let Some(action) = self.awaiting {
            match action {
                Request(shoe) if evidence().any(|(e, _)| e == Requested(Some(shoe))) => {
                    self.last_request_ms = Some(ctx.now_ms)
                }
                Donation {
                    shoe, recipient, ..
                }
                | Donated { shoe, recipient }
                    if evidence().any(|(e, _)| e == Donated { shoe, recipient }) =>
                {
                    self.donated.push((shoe, recipient))
                }
                _ => return Step::Act(wait("await matching club receipt")),
            }
            self.awaiting = None;
            return Step::Act(wait("refresh club after receipt"));
        }
        let Some((
            Member {
                active_request,
                cooldown_ms,
            },
            _,
        )) = evidence().find(|(e, _)| matches!(e, Member { .. }))
        else {
            return Step::Unavailable("unverified club membership");
        };
        let cfg = ctx.config;
        let mut request_blocked = false;
        if cfg.club_request_shoes && !self.request_open {
            let Some(shoe) = cfg.club_request_shoe_type else {
                return Step::Unavailable("missing requested shoe type");
            };
            if let Some((_, p)) = evidence().find(|(e, _)| *e == RequestMenu) {
                self.proposed = Some(RequestMenu);
                return Step::Act(tap(p, "open shoe request"));
            }
            match (active_request, cooldown_ms) {
                (Some(false), Some(0))
                    if can_submit_club_request(
                        Some(true),
                        false,
                        self.last_request_ms,
                        ctx.now_ms,
                    ) == ClubRequestDecision::Submit =>
                {
                    if let Some((e, p)) = evidence().find(|(e, _)| *e == Request(shoe)) {
                        self.proposed = Some(e);
                        return Step::Act(tap(p, "request configured shoe"));
                    }
                    request_blocked = true;
                }
                (Some(true), _) | (_, Some(1..)) | (Some(false), Some(0)) => {}
                _ => request_blocked = true,
            }
        }
        let donate = !cfg.club_donate_shoe_types.is_empty()
            && (ctx.policy.club_donate_unlimited || self.donated.is_empty());
        if donate {
            for (e, p) in evidence() {
                if let Offer { shoe, recipient } = e
                    && cfg.club_donate_shoe_types.contains(&shoe)
                    && !self.used_up.contains(&shoe)
                    && !self.donated.contains(&(shoe, recipient))
                {
                    self.proposed = Some(e);
                    return Step::Act(tap(p, "open shoe donation"));
                }
            }
            // The messages can come in after the room itself.
            let empty = self.donated.is_empty()
                && evidence().any(|(e, _)| e == End)
                && !evidence().any(|(e, _)| matches!(e, Offer { .. } | Donation { .. } | Unread));
            if (empty || evidence().any(|(e, _)| e == Unread))
                && ctx.now_ms.saturating_sub(*self.unread_since.get_or_insert(ctx.now_ms)) < UNREAD_MS
            {
                return Step::Act(wait("await readable shoe requests"));
            }
            let mut unread = false;
            for (e, p) in evidence() {
                if let Donation {
                    shoe,
                    recipient,
                    stock,
                    quantity,
                    enabled: true,
                } = e
                    && cfg.club_donate_shoe_types.contains(&shoe)
                    && !self.donated.contains(&(shoe, recipient))
                {
                    let Some(available) = stock else {
                        unread = true;
                        continue;
                    };
                    if quantity == 0 || quantity > available {
                        continue;
                    }
                    self.proposed = Some(e);
                    return Step::Act(tap(p, "donate verified shoe request"));
                }
            }
            if unread || !evidence().any(|(e, _)| e == End) {
                return Step::Defer("incomplete club donations");
            }
        }
        if request_blocked {
            return Step::Unavailable("unverified club request");
        }
        Step::Complete
    }
}
