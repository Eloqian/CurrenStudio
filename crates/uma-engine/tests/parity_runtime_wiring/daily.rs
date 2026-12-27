use super::*;

pub(super) fn verify_daily_controls() {
    let dcfg = DailyTaskConfig {
        team_trials: false,
        daily_races: false,
        club_shoes: false,
        legend_race: true,
        free_gacha: true,
        claim_presents: true,
        claim_missions: false,
        limited_shop: true,
        shop_whitelist: vec!["parfait".into()],
        ..Default::default()
    };
    let pcfg = DailyParityConfig {
        legend_runner_sort: LegendRunnerSort::EvaluationDesc,
        free_gacha_max_scans: 2,
        limited_shop_max_price: Some(100),
        limited_shop_max_total_spend: Some(150),
        ..Default::default()
    };
    let mut runner = DailyRunner::with_parity(&dcfg, &pcfg);
    assert_eq!(runner.active_task(), Some(DailyTaskKind::LegendRace));
    use uma_engine::daily_flow::{DailyChoice as C, DailyControls};
    let act =
        |r: &mut DailyRunner, obs: &DailyObservation<'_>, choices: &[(C, (i32, i32))], parity: &ParityFrameControls| {
            let intent = r.decide_with_parity(obs, &DailyControls { choices: Some(choices), ..Default::default() }, parity);
            r.note_dispatched(&intent);
            intent
        };
    let page = |scene| DailyObservation { scene, stable: true, ..Default::default() };
    let home = || page(SceneId::Home);
    let empty = ParityFrameControls::default();
    let mut obs = DailyObservation { tickets_remaining: Some(1), ..page(SceneId::LegendRace) };
    let p = ParityFrameControls {
        legend_sort: Some(LegendSortObservation {
            frame_id: 1,
            on_runner_select: true,
            sort_button: Some((1, 2)),
            ..Default::default()
        }),
        ..Default::default()
    };
    assert!(matches!(act(&mut runner, &home(), &[], &p), ActionIntent::Wait { .. }));
    assert!(matches!(act(&mut runner, &obs, &[], &p), ActionIntent::Wait { .. }));
    let select = [
        (C::RaceEvidence(RaceEvidence::Challengers { page: 1, limited: false, last: true }), (1, 1)),
        (C::Legend { slot: dcfg.legend_race_slot, limited: false }, (8, 8)),
    ];
    assert!(matches!(act(&mut runner, &obs, &select, &p), ActionIntent::Tap { x: 8, .. }));
    let eligible = [(
        C::RaceEvidence(RaceEvidence::Runners { slot: dcfg.legend_race_slot, limited: false, eligible_only: true }),
        (9, 9),
    )];
    assert!(matches!(act(&mut runner, &obs, &eligible, &p), ActionIntent::Tap { x: 1, y: 2, .. }));
    let completed = C::RaceEvidence(RaceEvidence::LegendDone { slot: dcfg.legend_race_slot, limited: false });
    act(&mut runner, &obs, &[(completed, (1, 1))], &empty);
    runner.decide(&home());

    assert_eq!(runner.active_task(), Some(DailyTaskKind::LimitedShop));
    let offers = [
        ShopOffer { item_name: "Parfait XL".into(), price: 200, purchased: false, target: (1, 1) },
        ShopOffer { item_name: "Parfait".into(), price: 80, purchased: false, target: (2, 2) },
    ];
    obs = DailyObservation { shop_offers: &offers, ..page(SceneId::LimitedShop) };
    let quote = [
        (C::Shop(ShopEvidence::Page { sale: 7, page: 1, at_bottom: true, unreadable: false }), (9, 9)),
        (C::Shop(ShopEvidence::Quote { currency: ShopCurrency::Coins, balance: 150, stock: 1, quantity: 1 }), (2, 2)),
    ];
    assert!(matches!(act(&mut runner, &obs, &quote, &empty), ActionIntent::ConsumableTap { x: 2, y: 2, .. }));
    runner.mark_consumable_reconciled();
    assert_eq!(runner.parity_state().shop_spent(), 80);
    act(&mut runner, &obs, &quote, &empty);
    runner.decide(&home());
    assert_eq!(runner.active_task(), Some(DailyTaskKind::FreeGacha));
    for sig in 1..=3 {
        let cues = [
            (C::Banner { signature: sig, frame: sig, count: Some(1), zero_tickets: true }, (1, 1)),
            (C::NextBanner, (6, 6)),
        ];
        let step = act(&mut runner, &page(SceneId::GachaMain), &cues, &empty);
        if sig <= 2 {
            assert!(matches!(step, ActionIntent::Tap { x: 6, y: 6, .. }));
        } else {
            assert!(matches!(step,ActionIntent::Wait{reason,..} if reason.contains("scan cap")));
        }
    }
    let gacha = runner.progress().into_iter().find(|t| t.kind == DailyTaskKind::FreeGacha).unwrap();
    assert!(matches!(gacha.status, DailyTaskStatus::Deferred { .. }));
    runner.decide(&home());
    assert_eq!(runner.active_task(), Some(DailyTaskKind::PresentsAndMissions));
    act(
        &mut runner,
        &page(SceneId::PresentsMissions),
        &[],
        &ParityFrameControls { presents_claimed: true, ..Default::default() },
    );
    runner.decide(&home());
    assert!(!runner.is_complete());
}
