use super::*;

#[test]
fn claim_permissions() {
    for gifts in [false, true] {
        for missions in [false, true] {
            let cfg = DailyTaskConfig {
                claim_presents: gifts,
                claim_missions: missions,
                ..off()
            };
            for (tab, allowed) in [
                (ClaimTab::Gifts, gifts),
                (ClaimTab::Daily, missions),
            ] {
                let mut r = DailyRunner::new(&cfg);
                assert_eq!(
                    r.active_task().is_some(),
                    gifts || missions
                );
                let d = DailyObservation {
                    primary_action: Some((5, 5)),
                    ..obs(S::PresentsMissions)
                };
                let a = decide(
                    &mut r,
                    0,
                    d,
                    &[C::Collection(CollectionEvidence::Claim(tab))],
                );
                assert_eq!(matches!(a, A::Tap { .. }), allowed);
            }
        }
    }
}

#[test]
fn claim_outcomes() {
    use ClaimOutcome::*;
    use ClaimTab::*;
    use CollectionEvidence::*;
    let mut r = DailyRunner::new(&DailyTaskConfig {
        claim_presents: true, claim_missions: true,
        ..off()
    });
    let d = obs(S::PresentsMissions);
    let c = C::Collection;
    let first = [c(Outcome(Gifts, Empty)), c(Open(Daily))];
    assert!(matches!(
        dispatch(&mut r, 1, d, &first),
        A::Tap { y: 1, .. }
    ));
    dispatch(&mut r, 2, d, &[c(Claim(Daily))]);
    assert!(matches!(
        dispatch(
            &mut r,
            3,
            d,
            &[c(Outcome(Daily, FullInventory)), c(Open(Main))]
        ),
        A::Tap { y: 1, .. }
    ));
    dispatch(&mut r, 4, d, &[c(Claim(Main))]);
    dispatch(&mut r, 5, d, &[c(Outcome(Main, Partial))]);
    let state = r.parity_state().collection();
    for (tab, result) in [
        (Gifts, Empty),
        (Daily, FullInventory),
        (Main, Partial),
        (Pass, Unavailable),
    ] {
        assert_eq!(state.outcome(tab), Some(result));
    }
    assert!(matches!(r.progress()[0].status, Status::Unavailable { .. }));
}

#[test]
fn banner_cycle() {
    let mut r = DailyRunner::new(&DailyTaskConfig {
        free_gacha: true,
        ..off()
    });
    let banner = |signature| C::Banner {
        signature,
        frame: 1,
        count: None,
        zero_tickets: false,
    };
    let paid = DailyObservation {
        paid_retry_required: true,
        ..obs(S::GachaMain)
    };
    let neutral = obs(S::GachaMain);
    assert!(matches!(
        dispatch(&mut r, 0, paid, &[banner(1), C::NextBanner]),
        A::Tap { .. }
    ));
    for v in [vec![C::NextBanner], vec![banner(1), C::NextBanner]] {
        assert!(matches!(dispatch(&mut r, 1, neutral, &v), A::Wait { .. }));
    }
    assert_eq!(r.parity_state().free_gacha_scans(), 1);
    assert!(matches!(
        dispatch(&mut r, 2, neutral, &[banner(2), C::NextBanner]),
        A::Tap { .. }
    ));
    // Back at the first banner: nothing is free until the next day.
    dispatch(&mut r, 3, neutral, &[banner(1), C::NextBanner]);
    assert_eq!(r.progress()[0].status, Status::SkippedNoTickets);

    // Back at a later one: a banner was misread, so the search is repeated.
    let mut r = DailyRunner::new(&DailyTaskConfig { free_gacha: true, ..off() });
    for (ms, sig) in [(0, 1), (1, 2), (2, 3), (3, 2)] {
        dispatch(&mut r, ms, neutral, &[banner(sig), C::NextBanner]);
    }
    assert!(matches!(r.progress()[0].status, Status::Deferred { .. }));
}

#[test]
fn free_draw_is_confirmed_once_and_completes_back_on_its_banner() {
    use RecruitEvidence::{Advance, Confirm};
    let banner = |count| C::Banner { signature: 5, frame: 1, count, zero_tickets: false };
    let page = obs(S::GachaMain);
    let mut r = DailyRunner::new(&DailyTaskConfig { free_gacha: true, ..off() });
    assert!(matches!(dispatch(&mut r, 0, page, &[C::Recruit(Confirm)]), A::Tap { .. }));
    // The banner still offers its free draw while the dialog closes.
    for (ms, cue) in [(1, C::Recruit(Confirm)), (2, banner(Some(1)))] {
        assert!(matches!(dispatch(&mut r, ms, page, &[cue, C::NextBanner]), A::Wait { .. }));
        assert_eq!(r.progress()[0].status, Status::Active);
    }
    for (ms, step) in [(3, 1), (5, 2)] {
        assert!(matches!(dispatch(&mut r, ms, page, &[C::Recruit(Advance(step))]), A::Tap { .. }));
        assert!(matches!(dispatch(&mut r, ms + 1, page, &[C::Recruit(Advance(step))]), A::Wait { .. }));
    }
    dispatch(&mut r, 7, page, &[banner(None), C::NextBanner]);
    assert_eq!(r.progress()[0].status, Status::Completed);
}

#[test]
fn a_film_is_skipped_without_taking_it_for_a_draw() {
    use RecruitEvidence::Advance;
    let banner = |signature, count| C::Banner { signature, frame: signature, count, zero_tickets: false };
    let page = obs(S::GachaMain);
    let film = [C::Recruit(Advance(1))];
    let mut r = DailyRunner::new(&DailyTaskConfig { free_gacha: true, ..off() });
    assert!(matches!(dispatch(&mut r, 0, page, &film), A::Tap { .. }));
    assert!(matches!(dispatch(&mut r, 100, page, &film), A::Wait { .. }));
    // The first banner has no free draw. The search goes on to the next one.
    for (ms, signature) in [(3000, 0), (6000, 1)] {
        assert!(matches!(dispatch(&mut r, ms, page, &[banner(signature, None), C::NextBanner]), A::Tap { .. }));
        assert_eq!(r.progress()[0].status, Status::Active);
    }
    dispatch(&mut r, 9000, page, &[banner(0, None), C::NextBanner]);
    assert_eq!(r.progress()[0].status, Status::SkippedNoTickets);
}

#[test]
fn a_draw_left_by_an_earlier_run_is_known_by_its_result() {
    use RecruitEvidence::Advance;
    let page = obs(S::GachaMain);
    let mut r = DailyRunner::new(&DailyTaskConfig { free_gacha: true, ..off() });
    for (ms, step) in [(0, 1), (3000, 2)] {
        assert!(matches!(dispatch(&mut r, ms, page, &[C::Recruit(Advance(step))]), A::Tap { .. }));
    }
    let banner = C::Banner { signature: 5, frame: 1, count: None, zero_tickets: false };
    dispatch(&mut r, 6000, page, &[banner, C::NextBanner]);
    assert_eq!(r.progress()[0].status, Status::Completed);
}

#[test]
fn a_button_that_moves_a_few_pixels_is_not_pressed_twice() {
    let mut r = DailyRunner::new(&DailyTaskConfig { daily_races: true, ..off() });
    let menu = |x| DailyObservation { task_entry: Some((K::DailyRaces, (x, 922))), ..obs(S::DailyMenu) };
    assert!(matches!(dispatch(&mut r, 0, menu(498), &[]), A::Tap { x: 498, .. }));
    assert!(matches!(dispatch(&mut r, 200, menu(493), &[]), A::Wait { .. }));
    // Another card in the same place in the flow is a new button.
    assert!(matches!(dispatch(&mut r, 400, menu(212), &[]), A::Tap { x: 212, .. }));
}

#[test]
fn draw_receipt() {
    use FreeGachaOutcome::*;
    for count in [1, 10] {
        let mut g = FreeGachaScanner::new(3);
        let offer = FreeGachaScanObs {
            banner_sig: Some(2),
            draw_count: Some(count),
            frame_id: 3,
            free_button: Some((3, 4)),
            ..Default::default()
        };
        assert!(matches!(g.step(&offer), Act(A::Tap { .. })));
        let quote = FreeGachaScanObs {
            confirm_dialog_open: true,
            confirm_says_free: true,
            confirm_currency_cost: Some(0),
            confirm_ticket_cost: Some(0),
            confirm_button: Some((1, 2)),
            frame_id: 4,
            ..offer
        };
        assert!(matches!(g.step(&quote), Act(A::Stop { .. })));
        g.step(&offer);
        g.dispatched();
        for bad in [
            FreeGachaScanObs {
                confirm_ticket_cost: None,
                ..quote
            },
            FreeGachaScanObs {
                confirm_ticket_cost: Some(1),
                ..quote
            },
            FreeGachaScanObs {
                confirm_says_free: false,
                ..quote
            },
            FreeGachaScanObs {
                confirm_currency_cost: Some(10),
                ..quote
            },
            FreeGachaScanObs {
                voucher_or_paid: true,
                ..quote
            },
            FreeGachaScanObs {
                banner_sig: Some(3),
                ..quote
            },
        ] {
            assert!(matches!(g.step(&bad), Act(A::Stop { .. })));
        }
        assert!(matches!(g.step(&quote), Act(A::Tap { .. })));
        g.dispatched();
        let result = FreeGachaScanObs {
            result: true,
            frame_id: 5,
            ..offer
        };
        assert!(matches!(
            g.step(&FreeGachaScanObs {
                frame_id: 4,
                ..result
            }),
            Act(A::Wait { .. })
        ));
        assert!(matches!(g.step(&offer), Act(A::Wait { .. })));
        assert_eq!(g.step(&result), Claimed);
    }
}

#[test]
fn club_policy() {
    use ClubEvidence::*;
    let mut cfg = DailyTaskConfig {
        club_shoes: true,
        ..off()
    };
    let c = C::Club;
    assert_eq!(
        DailyRunner::new(&cfg).progress()[0].status,
        Status::SkippedNoWork
    );
    cfg.club_request_shoes = true;
    cfg.club_request_shoe_type = Some(2);
    let d = obs(S::ClubHall);
    let member = c(Member {
        active_request: Some(false),
        cooldown_ms: Some(0),
    });
    let mut r = DailyRunner::new(&cfg);
    dispatch(&mut r, 0, d, &[c(NoClub)]);
    assert!(matches!(r.progress()[0].status, Status::Unavailable { .. }));
    let mut r = DailyRunner::new(&cfg);
    let req = [member, c(Request(1)), c(Request(2))];
    assert!(matches!(
        dispatch(&mut r, 0, d, &[c(Reward)]),
        A::Tap { .. }
    ));
    assert!(matches!(dispatch(&mut r, 1, d, &req), A::Tap { y: 2, .. }));
    dispatch(&mut r, 2, d, &[c(Requested(Some(2)))]);
    r.reset_daily_progress();
    assert!(matches!(
        dispatch(&mut r, CLUB_REQUEST_COOLDOWN_MS - 60000, d, &req),
        A::Wait { .. }
    ));
    r.reset_daily_progress();
    assert!(matches!(
        dispatch(&mut r, CLUB_REQUEST_COOLDOWN_MS + 2, d, &req),
        A::Tap { y: 2, .. }
    ));
    cfg.club_request_shoes = false;
    cfg.club_donate_shoe_types = vec![3];
    for unlimited in [false, true] {
        let policy = DailyParityConfig {
            club_donate_unlimited: unlimited,
            ..Default::default()
        };
        let mut r = DailyRunner::with_parity(&cfg, &policy);
        let offer = |recipient, enabled| {
            c(Donation {
                shoe: 3,
                recipient,
                enabled,
                stock: Some(2),
                quantity: 1,
            })
        };
        let batch = [
            member,
            offer(1, false),
            offer(2, true),
            offer(3, true),
            c(End),
        ];
        assert!(matches!(
            dispatch(&mut r, 1, d, &batch),
            A::Tap { y: 2, .. }
        ));
        dispatch(
            &mut r,
            2,
            d,
            &[c(Donated {
                shoe: 3,
                recipient: 2,
            })],
        );
        assert_eq!(
            matches!(dispatch(&mut r, 3, d, &batch), A::Tap { y: 3, .. }),
            unlimited
        );
    }
}

#[test]
fn club_due() {
    let cfg = DailyTaskConfig {
        club_shoes: true,
        club_donate_shoe_types: vec![3],
        ..off()
    };
    let mut r = DailyRunner::new(&cfg);
    dispatch(
        &mut r,
        0,
        obs(S::ClubHall),
        &[
            C::Club(ClubEvidence::Member {
                active_request: None,
                cooldown_ms: None,
            }),
        ],
    );
    assert!(matches!(
        r.progress()[0].status,
        Status::Deferred { due_ms: 900000, .. }
    ));
    r.resume();
    let home = DailyObservation {
        task_entry: Some((K::ClubShoes, (2, 1))),
        ..obs(S::Home)
    };
    assert!(matches!(decide(&mut r, 900000, home, &[]), A::Tap { .. }));
}

#[test]
fn shop_evidence() {
    let cfg = DailyTaskConfig {
        limited_shop: true,
        shop_whitelist: vec!["clock".into()],
        ..off()
    };
    let mut r = DailyRunner::with_parity(
        &cfg,
        &DailyParityConfig {
            limited_shop_max_price: Some(15),
            limited_shop_max_total_spend: Some(30),
            ..Default::default()
        },
    );
    let q = |currency| {
        C::Shop(ShopEvidence::Quote {
            currency,
            balance: 100,
            stock: 2,
            quantity: 2,
        })
    };
    let row = |name: &str, price| ShopOffer {
        item_name: name.into(),
        price,
        purchased: false,
        target: (1, 1),
    };
    let offers = [row("Silver Clock", 15)];
    let shop = DailyObservation {
        shop_offers: &offers,
        ..obs(S::LimitedShop)
    };
    let coins = q(ShopCurrency::Coins);
    assert!(matches!(
        dispatch(&mut r, 0, shop, &[page(2, false, false), coins]),
        A::Wait { .. }
    ));
    let offers = [row("Clock", 15)];
    let shop = DailyObservation {
        shop_offers: &offers,
        ..shop
    };
    assert!(matches!(
        dispatch(
            &mut r,
            1,
            shop,
            &[page(2, false, false), q(ShopCurrency::Premium)]
        ),
        A::Wait { .. }
    ));
    let cues = [page(2, true, false), coins];
    assert!(matches!(
        decide(&mut r, 2, shop, &cues),
        A::ConsumableTap { .. }
    ));
    assert_eq!(r.parity_state().shop_spent(), 0);
    let changed = DailyObservation {
        shop_offers: &[row("Clock", 16)],
        ..shop
    };
    assert!(matches!(decide(&mut r, 3, changed, &cues), A::Stop { .. }));
    r.resume();
    dispatch(&mut r, 4, shop, &cues);
    r.refresh_config(&off(), &Default::default());
    assert!(!r.reset_daily_progress());
    r.mark_consumable_reconciled();
    r.mark_consumable_reconciled();
    assert_eq!(r.parity_state().shop_spent(), 30);
    assert!(r.active_task().is_none());
    let mut r = DailyRunner::new(&cfg);
    dispatch(&mut r, 0, shop, &[page(1, true, true)]);
    assert!(matches!(r.progress()[0].status, Status::Deferred { .. }));
}
