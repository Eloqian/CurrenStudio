use super::harness::*;
use uma_core::{ConsumableKind::*, SceneId as S, *};
use uma_engine::daily_flow::{DailyChoice, DailyControls};
use uma_engine::{DailyTaskKind as K, *};

use DailyChoice as C;

fn obs(s: &Sim) -> DailyObservation<'static> {
    DailyObservation {
        scene: s.scene(),
        stable: true,
        rp_remaining: Some(s.n("rp") as u32),
        tickets_remaining: Some(1),
        ..Default::default()
    }
}

fn step(s: &Sim, d: &mut DailyRunner, cues: &[DailyChoice]) -> ActionIntent {
    let buttons: Vec<_> = cues.iter().enumerate().map(|(i, &cue)| (cue, s.p(i % 3))).collect();
    d.decide_with_controls(&obs(s), &DailyControls { choices: Some(&buttons), ..Default::default() })
}

fn choices(s: &mut Sim, d: &mut DailyRunner, options: &[DailyChoice], slot: usize, next: SceneId) {
    let a = step(s, d, options);
    let mut changes = vec![("tasks_performed", 1)];
    match options[slot] {
        C::Arena(ArenaEvidence::Lineup { .. }) => changes.extend([("rp", -1), ("trials_won", 1)]),
        C::Club(ClubEvidence::Donation { shoe, .. }) => changes
            .push((["speed_shoes", "stamina_shoes", "power_shoes", "guts_shoes", "wit_shoes"][usize::from(shoe) - 1], -1)),
        C::Club(ClubEvidence::Request(_)) => changes.push(("requests", 1)),
        _ => {}
    }
    s.tap(a.clone(), slot, next, &changes);
    d.note_dispatched(&a);
}

fn spend(
    s: &mut Sim,
    d: &mut DailyRunner,
    a: ActionIntent,
    kind: ConsumableKind,
    slot: usize,
    next: SceneId,
    delta: &[Delta],
) {
    s.spend(a.clone(), kind, slot, next, delta);
    d.note_dispatched(&a);
    assert!(!d.reset_daily_progress());
    d.mark_consumable_reconciled();
}

fn shop(s: &mut Sim, d: &mut DailyRunner) {
    let swipe = s.world.swipe(true);
    let page = |page| C::Shop(ShopEvidence::Page { sale: 1, page, at_bottom: page == 2, unreadable: false });
    let a = d.decide_with_controls(
        &obs(s),
        &DailyControls {
            choices: Some(&[(page(1), s.p(0))]),
            next_page: Some(ScrollGesture { from: swipe.from, to: swipe.to, duration_ms: swipe.duration_ms }),
        },
    );
    s.scroll(a.clone(), true, S::LimitedShop);
    d.note_dispatched(&a);
    let offers = ["hat", "training book"].map(|name| ShopOffer {
        item_name: name.into(),
        price: 15,
        purchased: false,
        target: s.p(usize::from(name == "training book")),
    });
    let quote = C::Shop(ShopEvidence::Quote { currency: ShopCurrency::Coins, balance: 50, stock: 1, quantity: 1 });
    let a = d.decide_with_controls(
        &DailyObservation { shop_offers: &offers, ..obs(s) },
        &DailyControls { choices: Some(&[(page(2), s.p(0)), (quote, s.p(1))]), next_page: None },
    );
    spend(s, d, a, BuyShopItem, 1, S::LimitedShop, &[("coins", -15), ("books", 1)]);
    s.quiet(step(s, d, &[page(2)]), false, "completed daily");
    assert_eq!(s.n("books"), 1);
}

fn arena(s: &mut Sim, d: &mut DailyRunner, opponent: u8) {
    use ArenaEvidence::*;
    choices(s, d, &[C::Arena(OpenRecovery)], 0, S::StaminaRecovery);
    let quote = RpQuote { item: 3, quantity: 1, balance: 1, restored: 1 };
    choices(s, d, &[C::Arena(Select { quote, frame_id: 1 })], 0, S::StaminaRecovery);
    let a = d.decide_with_controls(&obs(s), &DailyControls {
        choices: Some(&[(C::Arena(Confirm { quote, frame_id: 2 }), s.p(1))]),
        next_page: None,
    });
    spend(s, d, a, UseStaminaItem, 1, S::TeamTrials, &[("drinks", -1), ("rp", 1)]);
    let opponents = [1, 2, 3].map(|slot| C::Arena(Opponent { slot, gift: Some(false) }));
    choices(s, d, &opponents, usize::from(opponent - 1), S::TeamTrials);
    choices(
        s,
        d,
        &[C::Arena(Lineup { slot: opponent, boost: Some(false), stock: Some(0), selected: false, toggle: None })],
        0,
        S::TeamTrials,
    );
    choices(s, d, &[C::Arena(Result { slot: opponent })], 0, S::TeamTrials);
    assert_eq!((s.n("rp"), s.n("trials_won")), (0, 1));
    s.quiet(d.decide(&obs(s)), false, "completed daily");
}

fn club(s: &mut Sim, d: &mut DailyRunner) {
    use ClubEvidence::*;
    let member = C::Club(Member { active_request: Some(false), cooldown_ms: Some(0) });
    choices(s, d, &[member, C::Club(Request(2))], 1, S::ClubHall);
    s.quiet(step(s, d, &[C::Club(Requested(Some(2)))]), false, "receipt");
    for shoe in 1..=5 {
        let donation = C::Club(Donation { shoe, recipient: 7, stock: Some(1), quantity: 1, enabled: true });
        choices(s, d, &[member, donation], 1, S::ClubHall);
        s.quiet(step(s, d, &[C::Club(Donated { shoe, recipient: 7 })]), false, "receipt");
    }
    assert_eq!(s.n("requests"), 1);
    s.quiet(step(s, d, &[member, C::Club(End)]), false, "completed daily");
}

fn draw(s: &mut Sim, d: &mut DailyRunner) {
    for frame_id in 1..=3 {
        let parity = ParityFrameControls {
            free_gacha: Some(FreeGachaScanObs {
                frame_id,
                banner_sig: Some(4),
                draw_count: Some(1),
                free_button: Some(s.p(0)),
                confirm_dialog_open: frame_id == 2,
                confirm_says_free: true,
                confirm_currency_cost: Some(0),
                confirm_ticket_cost: Some(0),
                confirm_button: Some(s.p(1)),
                ..Default::default()
            }),
            ..Default::default()
        };
        let a = d.decide_with_parity(&obs(s), &DailyControls::default(), &parity);
        match frame_id {
            1 => s.tap(a.clone(), 0, S::GachaMain, &[]),
            2 => s.tap(a.clone(), 1, S::GachaResult, &[("draws", 1)]),
            _ => s.quiet(a.clone(), false, "completed daily"),
        }
        d.note_dispatched(&a);
    }
    assert_eq!(s.n("draws"), 1);
}

fn batch(size: Size, opponent: u8) -> Counts {
    let cfg = DailyTaskConfig {
        team_trials: true,
        daily_races: true,
        legend_race: true,
        club_shoes: true,
        limited_shop: true,
        claim_presents: true,
        free_gacha: true,
        team_trials_opponent: opponent,
        team_trials_rp_budget: 1,
        rp_recovery: RpRecoveryPolicy::DrinkOnly,
        daily_race_kind: if opponent == 2 { DailyRaceKind::Sp } else { DailyRaceKind::Money },
        legend_race_slot: 2,
        limited_legend_race: opponent != 1,
        club_request_shoes: true,
        club_request_shoe_type: Some(2),
        claim_missions: false,
        club_donate_shoe_types: vec![1, 2, 3, 4, 5],
        shop_whitelist: vec!["training book".into()],
        ..Default::default()
    };
    let mut d = DailyRunner::with_parity(
        &cfg,
        &DailyParityConfig {
            limited_shop_max_total_spend: Some(30),
            club_donate_unlimited: true,
            legend_runner_sort: LegendRunnerSort::KeepCurrent,
            ..Default::default()
        },
    );
    let mut s = Sim::new(
        size,
        ScenarioKind::Uaf,
        S::DailyMenu,
        &[
            ("carrots", 30),
            ("coins", 50),
            ("drinks", 1),
            ("rp", 0),
            ("speed_shoes", 1),
            ("stamina_shoes", 1),
            ("power_shoes", 1),
            ("guts_shoes", 1),
            ("wit_shoes", 1),
        ],
    );
    let routes = [
        (K::TeamTrials, S::TeamTrials),
        (K::DailyRaces, S::DailyRace),
        (K::LegendRace, S::LegendRace),
        (K::ClubShoes, S::ClubHall),
        (K::LimitedShop, S::LimitedShop),
        (K::FreeGacha, S::GachaMain),
        (K::PresentsAndMissions, S::PresentsMissions),
    ];
    for (kind, scene) in routes {
        use RaceEvidence::*;
        assert_eq!(d.active_task(), Some(kind));
        let a = d.decide(&DailyObservation { task_entry: Some((kind, s.p(2))), ..obs(&s) });
        s.tap(a.clone(), 2, scene, &[]);
        d.note_dispatched(&a);
        match kind {
            K::TeamTrials => arena(&mut s, &mut d, opponent),
            K::DailyRaces | K::LegendRace => {
                let entry = if kind == K::DailyRaces {
                    let kind = cfg.daily_race_kind;
                    choices(
                        &mut s,
                        &mut d,
                        &[C::Race(DailyRaceKind::Money), C::Race(DailyRaceKind::Sp)],
                        usize::from(kind == DailyRaceKind::Sp),
                        scene,
                    );
                    choices(&mut s, &mut d, &[C::RaceEvidence(Difficulty { kind, level: 2 })], 0, scene);
                    TicketRace::Daily { kind, difficulty: 2, quantity: 1 }
                } else {
                    let limited = cfg.limited_legend_race;
                    choices(
                        &mut s,
                        &mut d,
                        &[
                            C::RaceEvidence(Challengers { page: 1, limited, last: true }),
                            C::Legend { slot: 2, limited: false },
                            C::Legend { slot: 2, limited: true },
                        ],
                        1 + usize::from(limited),
                        scene,
                    );
                    choices(
                        &mut s,
                        &mut d,
                        &[C::RaceEvidence(Runners { slot: 2, limited, eligible_only: true }), C::RaceEvidence(Runner(9))],
                        1,
                        scene,
                    );
                    TicketRace::Legend { slot: 2, limited, runner: 9 }
                };
                choices(&mut s, &mut d, &[C::RaceEvidence(TicketEntry(entry))], 0, scene);
                let receipt = d.decide_with_controls(
                    &DailyObservation { tickets_remaining: Some(0), ..obs(&s) },
                    &DailyControls { choices: Some(&[(C::RaceEvidence(Reward(entry)), s.p(0))]), next_page: None },
                );
                s.quiet(receipt, false, "completed daily");
            }
            K::ClubShoes => club(&mut s, &mut d),
            K::LimitedShop => shop(&mut s, &mut d),
            K::FreeGacha => draw(&mut s, &mut d),
            K::PresentsAndMissions => {
                choices(&mut s, &mut d, &[C::Collection(CollectionEvidence::Claim(ClaimTab::Gifts))], 0, scene);
                let outcome = C::Collection(CollectionEvidence::Outcome(ClaimTab::Gifts, ClaimOutcome::Claimed));
                s.quiet(step(&s, &mut d, &[outcome]), false, "completed daily");
            }
        }
        let home = d.decide(&DailyObservation { home_button: Some(s.p(1)), ..obs(&s) });
        s.tap(home.clone(), 1, S::Home, &[]);
        d.note_dispatched(&home);
    }
    assert!(d.is_complete());
    assert_eq!(d.rp_spent(), 1);
    let progress = d.progress();
    assert_eq!(progress.len(), 7);
    for task in &progress {
        match task.kind {
            K::TeamTrials => assert_eq!(task.status, DailyTaskStatus::SkippedNoTickets),
            _ => assert!(task.status == DailyTaskStatus::Completed && task.attempts > 0),
        }
    }
    assert_eq!(progress.iter().map(|t| t.consumed_count).sum::<u32>(), 2);
    assert!(d.reset_daily_progress());
    assert!(d.progress().iter().all(|t| t.status == DailyTaskStatus::Pending && t.attempts == 0 && t.consumed_count == 0));
    assert_eq!((d.active_task(), d.rp_spent()), (Some(K::TeamTrials), 0));
    s.counts()
}

pub fn run(size: Size) -> Counts {
    let mut total = Counts::default();
    for n in 1..=3 {
        total += batch(size, n);
    }
    total
}
