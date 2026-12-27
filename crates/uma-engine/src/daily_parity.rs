//! Policies and controllers for observed daily tasks.
mod arena;
mod club;
mod collection;
mod gacha;
mod races;
mod shop;
pub use arena::*;
pub use club::*;
pub use collection::*;
pub use gacha::*;
pub use races::*;
pub use shop::*;

use uma_core::{DailyTaskConfig, ParfaitPolicy};

#[derive(Debug, Clone, Copy, Default)]
pub struct ParfaitObs {
    pub boost_chance_active: bool,
    pub opponent_has_gift: bool,
    pub has_parfait_stock: bool,
}

/// Evaluates whether to consume a parfait/ice-cream item in Team Trials.
pub const fn should_use_parfait(policy: ParfaitPolicy, obs: ParfaitObs) -> bool {
    if !obs.has_parfait_stock {
        return false;
    }
    match policy {
        ParfaitPolicy::Off => false,
        ParfaitPolicy::Always => true,
        ParfaitPolicy::OnBoostChance => obs.boost_chance_active,
        ParfaitPolicy::OnGiftOpponent => obs.opponent_has_gift,
        ParfaitPolicy::BoostOrGift => obs.boost_chance_active || obs.opponent_has_gift,
    }
}

/// Tracks independent completion of daily presents and missions claims.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PresentsMissionsTracker {
    pub want_presents: bool,
    pub want_missions: bool,
    pub presents_done: bool,
    pub missions_done: bool,
}

impl PresentsMissionsTracker {
    pub fn from_config(cfg: &DailyTaskConfig) -> Self {
        let want_presents = cfg.claim_presents;
        let want_missions = cfg.claim_missions;
        Self {
            want_presents,
            want_missions,
            presents_done: !want_presents,
            missions_done: !want_missions,
        }
    }

    pub fn record_presents_claimed(&mut self) {
        self.presents_done = true;
    }

    pub fn record_missions_claimed(&mut self) {
        self.missions_done = true;
    }

    pub const fn is_complete(self) -> bool {
        self.presents_done && self.missions_done
    }
}

/// Checks whether a limited-shop offer fits both per-item and cumulative spend budgets.
pub fn shop_offer_within_budget(
    price: u32,
    spent_so_far: u32,
    max_price: Option<u32>,
    max_total: Option<u32>,
) -> bool {
    if max_price.is_some_and(|cap| price > cap) {
        return false;
    }
    if let Some(total_cap) = max_total
        && spent_so_far
            .checked_add(price)
            .is_none_or(|next| next > total_cap)
    {
        return false;
    }
    true
}

pub const CLUB_REQUEST_COOLDOWN_MS: u64 = 8 * 60 * 60 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClubRequestDecision {
    Submit,
    NoClub,
    AlreadyRequested,
    Cooldown { remaining_ms: u64 },
    AwaitObservation,
}

pub fn can_submit_club_request(
    has_club: Option<bool>,
    already_requested: bool,
    last_request_ms: Option<u64>,
    now_ms: u64,
) -> ClubRequestDecision {
    match has_club {
        None => return ClubRequestDecision::AwaitObservation,
        Some(false) => return ClubRequestDecision::NoClub,
        Some(true) => {}
    }
    if already_requested {
        return ClubRequestDecision::AlreadyRequested;
    }
    if let Some(last) = last_request_ms {
        let elapsed = now_ms.saturating_sub(last);
        if elapsed < CLUB_REQUEST_COOLDOWN_MS {
            return ClubRequestDecision::Cooldown {
                remaining_ms: CLUB_REQUEST_COOLDOWN_MS - elapsed,
            };
        }
    }
    ClubRequestDecision::Submit
}
