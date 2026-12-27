use crate::daily_flow::DailyChoice;
use crate::{DailyObservation, ObservedControls, ShopEvidence};

pub(super) fn shop_receipt(
    key: &str,
    value: &str,
    obs: &DailyObservation<'_>,
    controls: &ObservedControls,
) -> bool {
    let Some((owner, item)) = key
        .strip_prefix("daily-shop-")
        .and_then(|rest| rest.split_once('-'))
    else {
        return false;
    };
    let mut fields = owner.split(':');
    let (Some(attempt), Some(sale), Some(total), None) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return false;
    };
    let (Ok(_), Ok(sale), Ok(total)) = (
        attempt.parse::<u32>(),
        sale.parse::<u64>(),
        total.parse::<u32>(),
    ) else {
        return false;
    };
    if total == 0 || value.parse::<u32>() != Ok(total) || item.trim().is_empty() {
        return false;
    }
    let mut pages =
        controls
            .daily_choices
            .iter()
            .flatten()
            .filter_map(|(choice, _)| match choice {
                DailyChoice::Shop(ShopEvidence::Page { sale, .. }) => Some(*sale),
                _ => None,
            });
    pages.next() == Some(sale)
        && pages.next().is_none()
        && obs
            .shop_offers
            .iter()
            .any(|o| o.purchased && o.item_name.trim() == item)
}
