//! Per-suite owners. Task switches (including shop visits) never reset another controller.
use crate::daily_flow::{DailyFrame, DailyTaskKind as K, Step};
use crate::daily_parity::{
    ArenaState, ClubState, CollectionState, FreeGachaScanner,
    PresentsMissionsTracker, RacesState, ShopState,
};
use uma_core::{DailyParityConfig, DailyTaskConfig};

#[derive(Debug, Clone)]
pub struct DailyParityState {
    pub(crate) races: RacesState,
    pub(crate) arena: ArenaState,
    pub(crate) club: ClubState,
    pub(crate) shop: ShopState,
    pub(crate) gacha: FreeGachaScanner,
    collection: CollectionState,
}

impl DailyParityState {
    pub fn new(cfg: &DailyTaskConfig, policy: &DailyParityConfig) -> Self {
        Self {
            races: Default::default(),
            arena: Default::default(),
            club: Default::default(),
            shop: Default::default(),
            gacha: FreeGachaScanner::new(policy.free_gacha_max_scans),
            collection: CollectionState::new(PresentsMissionsTracker::from_config(cfg)),
        }
    }

    pub fn shop_spent(&self) -> u32 {
        self.shop.spent
    }
    pub fn free_gacha_scans(&self) -> u8 {
        self.gacha.scans()
    }
    pub fn presents_missions(&self) -> PresentsMissionsTracker {
        self.collection.tracker
    }
    pub fn collection(&self) -> &CollectionState {
        &self.collection
    }

    pub(crate) fn pending_result(&self) -> bool {
        self.races.pending_result()
            || self.gacha.pending_result()
            || self.club.pending_result()
            || self.arena.pending_result()
            || self.collection.pending_result()
    }

    pub(crate) fn coverage(&self, kind: K) -> usize {
        match kind {
            K::FreeGacha => self.gacha.coverage(),
            K::LimitedShop => self.shop.coverage(),
            K::PresentsAndMissions => self.collection.coverage(),
            K::ClubShoes => self.club.receipts(),
            K::DailyRaces | K::LegendRace => self.races.settled(),
            K::TeamTrials => self.arena.turned(),
        }
    }

    pub(crate) fn step(&mut self, kind: K, ctx: &DailyFrame<'_>) -> Step {
        match kind {
            K::DailyRaces | K::LegendRace => self.races.step(ctx),
            K::ClubShoes => self.club.step(ctx),
            K::FreeGacha => self.gacha.observe(ctx),
            K::PresentsAndMissions => self.collection.step(ctx),
            K::LimitedShop => self.shop.step(ctx),
            K::TeamTrials => self.arena.step(ctx),
        }
    }

    /// The pages of the closed game are gone, and with them every choice made on them.
    /// A result that is still open stays open.
    pub(crate) fn revoke(&mut self) {
        self.races.revoke();
        self.arena.revoke();
        self.club.revoke();
        self.gacha.revoke();
        self.collection.revoke();
    }

    pub(crate) fn cancel_spend(&mut self, kind: K) {
        match kind {
            K::LimitedShop => self.shop.cancel(),
            K::TeamTrials => {
                let spent = self.arena.rp_spent();
                self.arena = Default::default();
                self.arena.restore_spent(spent);
            }
            _ => {}
        }
    }

    pub(crate) fn dispatched(&mut self, kind: K) {
        match kind {
            K::DailyRaces | K::LegendRace => self.races.dispatched(),
            K::ClubShoes => self.club.dispatched(),
            K::FreeGacha => self.gacha.dispatched(),
            K::PresentsAndMissions => self.collection.dispatched(),
            K::LimitedShop => self.shop.dispatched(),
            K::TeamTrials => self.arena.dispatched(),
        }
    }
}
