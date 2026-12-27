//! Fixing one factor when a career ends, with 指定因子通行证 only. Jewels are never spent on it.
use super::{RunKey, RunResults, run_key};
use crate::scenarios::{ScenarioContext, navigate, tap, wait};
use uma_core::ActionIntent;
use uma_vision::{FactorOrderPage as Page, OrderPrice};

/// How long a price may stay unread, or a factor without its check mark, before going on without it.
const PATIENCE_MS: u64 = 5_000;
/// One picture can miss the ribbon of the pass above a printed price.
const PRICE_MS: u64 = 2_000;

pub(super) struct Order {
    run: RunKey,
    /// The wish being tried. Past the last one, the career ends without a fixed factor.
    wish: usize,
    /// The list showed the check mark on it.
    checked: bool,
    /// When the page now waited on was first seen.
    since: Option<u64>,
}

impl Order {
    fn waited(&mut self, now_ms: u64, limit: u64) -> bool {
        now_ms.saturating_sub(*self.since.get_or_insert(now_ms)) >= limit
    }

    fn next(&mut self) {
        self.wish += 1;
        self.checked = false;
        self.since = None;
    }

    /// The career ends by the other card.
    fn give_up(&mut self, wishes: &[String]) -> Option<ActionIntent> {
        self.wish = wishes.len();
        None
    }
}

impl RunResults {
    /// None where the career ends as it does without a wish.
    pub(super) fn order_factor(&mut self, ctx: &ScenarioContext<'_>) -> Option<ActionIntent> {
        let page = ctx.skill_list.factor_order.as_ref()?;
        let wishes = &ctx.config.factor_targets.order;
        let run = run_key(&ctx.game.identity);
        if self.order.as_ref().is_none_or(|order| order.run != run) {
            self.order = Some(Order { run, wish: 0, checked: false, since: None });
        }
        let order = self.order.as_mut()?;
        let wish = wishes.get(order.wish);
        Some(match page {
            Page::Card { open, price } => {
                wish?;
                match (price, open) {
                    (OrderPrice::Pass, Some(open)) => {
                        order.since = None;
                        tap(*open, "fix a factor with the pass")
                    }
                    (OrderPrice::Paid, _) if order.waited(ctx.now_ms, PRICE_MS) => return order.give_up(wishes),
                    _ if order.waited(ctx.now_ms, PATIENCE_MS) => return order.give_up(wishes),
                    _ => wait("await the price of fixing a factor"),
                }
            }
            // The other card asks this while the pass is active. A wish is still tried first.
            Page::NotFixed { cancel, .. } if wish.is_some() => tap(*cancel, "go back to fix a factor"),
            Page::NotFixed { go, .. } => navigate(*go, "end the career without a fixed factor"),
            Page::Review { chosen, pass, pick, go, cancel } => {
                let Some(wish) = wish else {
                    return Some(tap(*cancel, "leave the page that fixes a factor"));
                };
                let fixed = chosen.map_or(order.checked, |chosen| chosen == wish);
                let (button, reason) = if !*pass {
                    // Without the pass this page takes jewels, so the career ends by the other card.
                    (&None, "")
                } else if fixed {
                    (go, "end the career with the fixed factor")
                } else {
                    (pick, "choose the factor to fix")
                };
                match button {
                    Some(p) => {
                        order.since = None;
                        tap(*p, reason)
                    }
                    None if order.waited(ctx.now_ms, PATIENCE_MS) => {
                        order.wish = wishes.len();
                        tap(*cancel, "leave the page that fixes a factor")
                    }
                    None => wait("await the button that fixes a factor"),
                }
            }
            Page::List { rows, confirm, cancel } => {
                let Some(wish) = wish else {
                    return Some(tap(*cancel, "leave the list of factors"));
                };
                let row = rows.iter().find(|row| row.factor == wish);
                match (row, confirm) {
                    (Some(row), Some(confirm)) if row.chosen == Some(true) => {
                        (order.checked, order.since) = (true, None);
                        tap(*confirm, "confirm the factor to fix")
                    }
                    // An aptitude below A cannot be chosen.
                    _ if order.waited(ctx.now_ms, PATIENCE_MS) => {
                        order.next();
                        wait("try the next factor to fix")
                    }
                    (Some(row), _) if row.chosen == Some(false) => tap(row.tap, "select the factor to fix"),
                    _ => wait("await the list of factors"),
                }
            }
        })
    }
}

#[cfg(test)]
#[path = "order_tests.rs"]
mod tests;
