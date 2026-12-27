use super::harness::*;
use uma_core::{SceneId::*, *};
use uma_engine::*;

pub fn run(size: Size) -> Counts {
    let cfg = AppConfig {
        prep: PrepConfig {
            trainee_id: Some(51),
            require_mlb_friend: true,
            prefer_friend_only: true,
            double_tp_event: true,
            time_saver_mode: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut s = Sim::new(
        size,
        ScenarioKind::Uaf,
        PrepScenario,
        &[
            ("tp", 100),
            ("double", 0),
            ("saver", 0),
            ("trainee", 50),
            ("support", 0),
        ],
    );
    let settings = |s: &mut Sim| {
        route!(s, &cfg, |c| {
            c.prep.double_tp = Some(PrepToggle {
                enabled: s.n("double") == 1,
                button: s.p(0),
            });
            c.prep.time_saver = Some(PrepToggle {
                enabled: s.n("saver") == 1,
                button: s.p(1),
            });
            c.prep.scenario_button = Some(s.p(4));
        })
    };
    for (slot, key, delta) in [(0, "double", 1), (1, "saver", 1)] {
        let a = settings(&mut s);
        s.tap(a, slot, PrepScenario, &[(key, delta)]);
    }
    let a = settings(&mut s);
    s.tap(a, 4, PrepTrainee, &[]);
    for selected in [false, true] {
        let a = route!(s, &cfg, |c| {
            c.prep.observed_trainee_id = Some(s.n("trainee") as u32);
            c.prep.trainee_grid = Some(TraineeGrid {
                page: "roster".into(),
                top: 1,
                hits: vec![(0, s.p(0))],
                unread: false,
                later: s.world.swipe(true),
                page_limit: 9,
            });
            c.prep.confirm_button = Some(s.p(1));
        });
        if selected {
            s.tap(a, 1, PrepLegacy, &[]);
        } else {
            s.tap(a, 0, PrepTrainee, &[("trainee", 1)]);
        }
    }
    let a = route!(s, &cfg, |c| {
        c.prep.legacy_summary = Some(LegacySummary { occupied: [true; 2], ..Default::default() });
        c.prep.confirm_button = Some(s.p(1));
    });
    s.tap(a, 1, PrepDeck, &[]);
    for selected in [false, true] {
        let a = route!(s, &cfg, |c| {
            c.prep.friend_slot_button = Some(s.p(4));
            if selected {
                c.prep.observed_borrow_card_id = Some(s.n("support") as u32);
                c.prep.observed_borrow_mlb = Some(true);
                c.prep.observed_borrow_is_friend = Some(true);
            }
            c.prep.observed_friend_supports = [(false, true), (true, false), (true, true)]
                .into_iter()
                .enumerate()
                .map(|(i, (mlb, is_friend))| FriendSupport {
                    card_id: Some(i as u32 + 1),
                    mlb,
                    is_friend,
                    already_in_deck: false,
                    target: s.p(i),
                    selected: s.n("support") == i as i32 + 1,
                })
                .collect();
            c.prep.confirm_button = Some(s.p(3));
        });
        if selected {
            s.tap(a, 3, PrepConfirm, &[]);
        } else {
            s.tap(a, 2, PrepDeck, &[("support", 3)]);
        }
    }
    let a = route!(s, &cfg, |c| {
        c.prep.observed_trainee_id = Some(51);
        c.prep.double_tp = Some(PrepToggle { enabled: s.n("double") == 1, button: s.p(0) });
        c.prep.confirm_button = Some(s.p(1));
    });
    s.tap(a, 1, Training, &[("tp", -60)]);
    assert_eq!(s.n("tp"), 40);
    let mut counts = s.counts();
    let mut recovery = Sim::new(
        size,
        ScenarioKind::Uaf,
        StaminaRecovery,
        &[("tp", 15), ("drinks", 1)],
    );
    let mut drink_cfg = cfg.clone();
    drink_cfg.prep.tp_recovery = TpRecoveryPolicy::DrinkOnly;
    for confirm in [false, true] {
        let a = route!(recovery, &drink_cfg, |c| {
            if confirm {
                c.prep.drink = Some(DrinkOffer { confirm: recovery.p(2), count: 1, tp: 30 });
            } else {
                c.prep.stamina_item = Some(recovery.p(1));
            }
        });
        if confirm {
            recovery.spend(
                a,
                ConsumableKind::UseStaminaItem,
                2,
                PrepScenario,
                &[("drinks", -1), ("tp", 30)],
            );
        } else {
            recovery.tap(a, 1, StaminaRecovery, &[]);
        }
    }
    counts += recovery.counts();
    for (scene, skills) in [(SkillPurchase, true), (FactorResult, false)] {
        let mut sim = Sim::new(size, ScenarioKind::Uaf, scene, &[]);
        let mut cfg = cfg.clone();
        cfg.prep.stop_before_skills = skills;
        cfg.prep.stop_before_factors = !skills;
        let a = sim.decide(&sim.view().context(&cfg));
        sim.quiet(
            a,
            true,
            if skills {
                "before skills"
            } else {
                "before factors"
            },
        );
        counts += sim.counts();
    }
    counts
}
