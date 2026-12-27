use super::shop_offer_within_budget;
use crate::daily_flow::{DailyChoice, DailyFrame, Step, tap, wait};
use crate::flow::Point;
use uma_core::{ActionIntent, ConsumableKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShopCurrency {
    Coins,
    Premium,
}

/// Quote evidence is joined to the legacy receipt row by its unique buy control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShopEvidence {
    ReturnToParent,
    /// The menu of exchanges, with the sale tile out of view.
    Menu,
    /// The sale tile of that menu.
    OpenSale,
    Page {
        sale: u64,
        page: u64,
        at_bottom: bool,
        unreadable: bool,
    },
    Quote {
        currency: ShopCurrency,
        balance: u32,
        stock: u32,
        quantity: u32,
    },
}

/// Longer than a dropped tap takes to be sent again.
const NO_SALE_MS: u64 = 6_000;

#[derive(Debug, Clone, Default)]
pub(crate) struct ShopState {
    pub spent: u32,
    pub sale: Option<u64>,
    closed: Vec<u64>,
    prices: Vec<(String, u32)>,
    purchased: Vec<String>,
    proposed: Option<(String, u32)>,
    pending: Option<(String, u32)>,
    pages: Vec<u64>,
    scrolling: Option<u64>,
    opened_at: Option<u64>,
}

impl ShopState {
    pub fn available(&self, sale: u64) -> bool {
        !self.closed.contains(&sale)
    }

    pub fn visit(&mut self, sale: u64) {
        if self.sale != Some(sale) {
            self.sale = Some(sale);
            self.prices.clear();
            self.purchased.clear();
            self.pages.clear();
            self.scrolling = None;
        }
    }

    pub fn coverage(&self) -> usize {
        self.pages.len()
    }

    pub fn dispatched(&mut self) {
        if self.proposed.is_some() {
            self.pending = self.proposed.take();
        } else {
            self.scrolling = self.pages.last().copied();
        }
    }

    pub(crate) fn cancel(&mut self) {
        self.pending = None;
    }

    pub fn reconcile(&mut self) {
        if let Some((name, cost)) = self.pending.take() {
            self.spent += cost;
            self.purchased.push(name);
        }
    }

    /// Without an open sale the tile only answers with a notice.
    fn open_sale(&mut self, ctx: &DailyFrame<'_>, entry: ShopEvidence, p: Point) -> Step {
        if entry == ShopEvidence::Menu {
            return Step::Act(ctx.next_page.map_or_else(
                || wait("await shop menu"),
                |s| s.intent("scroll to the limited sale"),
            ));
        }
        match self.opened_at {
            Some(at) if ctx.now_ms.saturating_sub(at) >= NO_SALE_MS => Step::Defer("no limited sale open"),
            Some(_) => Step::Act(wait("await limited sale")),
            None => {
                self.opened_at = Some(ctx.now_ms);
                Step::Act(tap(p, "open limited sale"))
            }
        }
    }

    pub fn step(&mut self, ctx: &DailyFrame<'_>) -> Step {
        use ShopEvidence::*;
        self.proposed = None;
        let rows = || {
            ctx.choices.iter().filter_map(|&(choice, p)| match choice {
                DailyChoice::Shop(e) => Some((e, p)),
                _ => None,
            })
        };
        if let Some((entry, p)) = rows().find(|(e, _)| matches!(e, Menu | OpenSale)) {
            return self.open_sale(ctx, entry, p);
        }
        let mut pages = rows().filter(|(e, _)| matches!(e, Page { .. }));
        let Some((
            Page {
                sale,
                page,
                at_bottom,
                unreadable,
            },
            _,
        )) = pages.next()
        else {
            return Step::Act(wait("await verified sale and list boundary"));
        };
        if pages.next().is_some()
            || !self.available(sale)
            || self
                .sale
                .is_some_and(|s| s != sale && !self.closed.contains(&s))
        {
            return Step::Unavailable("shop sale identity changed");
        }
        self.visit(sale);
        if self.scrolling == Some(page) {
            return Step::Act(wait("await shop list movement"));
        }
        self.scrolling = None;
        if !self.pages.contains(&page) {
            self.pages.push(page)
        }
        if unreadable {
            return Step::Defer("unreadable shop rows");
        }
        for offer in ctx.obs.shop_offers.iter().filter(|o| !o.purchased) {
            let name = offer.item_name.trim().to_lowercase();
            if name.is_empty()
                || self.purchased.contains(&name)
                || !ctx
                    .config
                    .shop_whitelist
                    .iter()
                    .any(|s| s.trim().to_lowercase() == name)
            {
                continue;
            }
            let mut quotes =
                rows().filter(|(e, p)| *p == offer.target && matches!(e, Quote { .. }));
            let Some((
                Quote {
                    currency,
                    balance,
                    stock,
                    quantity,
                },
                _,
            )) = quotes.next()
            else {
                return Step::Defer("missing shop quote");
            };
            if quotes.next().is_some()
                || ctx
                    .obs
                    .shop_offers
                    .iter()
                    .filter(|o| o.target == offer.target)
                    .count()
                    != 1
            {
                return Step::Unavailable("ambiguous shop row");
            }
            if currency != ShopCurrency::Coins || stock == 0 {
                continue;
            }
            let Some(cost) = offer.price.checked_mul(quantity) else {
                return Step::Pause("invalid shop total");
            };
            if let Some((_, old)) = self.prices.iter().find(|(n, _)| *n == name) {
                if *old != offer.price {
                    return Step::Pause("shop price changed");
                }
            } else {
                self.prices.push((name.clone(), offer.price))
            }
            if quantity == 0 || offer.price == 0 {
                return Step::Defer("invalid shop quantity or price");
            }
            if ctx.policy.limited_shop_max_total_spend.is_none() {
                return Step::Unavailable("shop spend cap required");
            }
            if quantity > stock
                || cost > balance
                || ctx
                    .policy
                    .limited_shop_max_price
                    .is_some_and(|cap| offer.price > cap)
                || !shop_offer_within_budget(
                    cost,
                    self.spent,
                    None,
                    ctx.policy.limited_shop_max_total_spend,
                )
            {
                continue;
            }
            self.proposed = Some((name, cost));
            return Step::Act(ActionIntent::ConsumableTap {
                x: offer.target.0,
                y: offer.target.1,
                consumable: ConsumableKind::BuyShopItem,
                action_key: format!(
                    "daily-shop-{}:{}:{}-{}",
                    ctx.attempt,
                    sale,
                    cost,
                    offer.item_name.trim()
                ),
                reason: "buy verified coin offer".into(),
            });
        }
        if at_bottom {
            self.closed.push(sale);
            return Step::Complete;
        }
        Step::Act(ctx.next_page.map_or_else(
            || wait("await shop coverage"),
            |s| s.intent("scroll shop offers"),
        ))
    }
}
