use super::*;

#[test]
fn a_drink_is_confirmed_from_its_dialog_and_only_when_drinks_are_allowed() {
    let recover = |tp_recovery, obs: &_| PrepFlow::decide(StaminaRecovery,
        &PrepConfig { tp_recovery, ..Default::default() }, obs, 12);
    let mut obs = PrepObservation { stamina_item: Some((2, 2)), ..Default::default() };
    assert!(matches!(recover(Wait, &obs), ActionIntent::Wait { .. }));
    tapped(recover(DrinkOnly, &obs), (2, 2));
    obs = PrepObservation { drink: Some(DrinkOffer { confirm: (9, 9), count: 1, tp: 30 }), ..Default::default() };
    assert!(matches!(recover(Wait, &obs), ActionIntent::Wait { .. }));
    spent(recover(DrinkOnly, &obs), UseStaminaItem, "prep-tp-drink-1-tp30-12", (9, 9));
}

/// Jewels, carrots and money: whatever else the page shows, only its exit is tapped.
#[test]
fn a_page_with_nothing_but_paid_items_is_closed() {
    let cfg = PrepConfig { tp_recovery: DrinkOnly, ..Default::default() };
    let mut obs = PrepObservation {
        carrot_item_present: true, stamina_item: Some((3, 4)), drink: Some(DrinkOffer { confirm: (3, 4), count: 1, tp: 30 }),
        ..Default::default()
    };
    assert!(matches!(PrepFlow::decide(StaminaRecovery, &cfg, &obs, 12), ActionIntent::Wait { .. }));
    obs.confirm_button = Some((20, 20));
    tapped(PrepFlow::decide(StaminaRecovery, &cfg, &obs, 12), (20, 20));
}
