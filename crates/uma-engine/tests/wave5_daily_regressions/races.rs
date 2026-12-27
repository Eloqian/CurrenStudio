use uma_core::{ActionIntent, DailyRaceKind::Money, DailyTaskConfig, LegendRunnerSort, SceneId};
use uma_engine::daily_flow::{DailyChoice as C, DailyControls};
use uma_engine::{
    DailyObservation, DailyRacePlan, DailyRunner, DailyTaskStatus as Status,
    LegendRunnerSortController, LegendSortDecision as Sort, LegendSortObservation, LegendSortPhase,
    ParityFrameControls, RaceEvidence as E, ScrollGesture, SortOrder, TicketRace,
};

fn runner(legend: bool) -> DailyRunner {
    DailyRunner::new(&DailyTaskConfig {
        team_trials: false,
        daily_races: !legend,
        legend_race: legend,
        legend_race_slot: 7,
        club_shoes: false,
        claim_presents: false, claim_missions: false,
        ..Default::default()
    })
}

fn frame(scene: SceneId, tickets: Option<u32>) -> DailyObservation<'static> {
    DailyObservation {
        scene,
        tickets_remaining: tickets,
        stable: true,
        ..Default::default()
    }
}

fn observe(
    runner: &mut DailyRunner,
    now: u64,
    obs: DailyObservation<'_>,
    choices: &[C],
) -> ActionIntent {
    let cues: Vec<_> = choices
        .iter()
        .enumerate()
        .map(|(i, &choice)| (choice, (1, i as i32)))
        .collect();
    let controls = DailyControls {
        choices: Some(&cues),
        next_page: Some(ScrollGesture {
            from: (1, 8),
            to: (1, 3),
            duration_ms: 300,
        }),
    };
    let action = runner.decide_at(now, &obs, &controls, &ParityFrameControls::default());
    runner.note_dispatched(&action);
    action
}

#[test]
fn race_ticket_delta() {
    use C::RaceEvidence as race;
    for tickets in [None, Some(0)] {
        let mut r = runner(false);
        let obs = frame(SceneId::DailyRace, tickets);
        assert!(matches!(
            observe(&mut r, 1, obs, &[C::Race(Money)]),
            ActionIntent::Wait { .. }
        ));
        // A counter that never appears is given up after a while.
        observe(&mut r, 10_001, obs, &[C::Race(Money)]);
        assert!(matches!(
            (tickets, &r.progress()[0].status),
            (None, Status::Deferred { .. }) | (Some(0), Status::SkippedNoTickets)
        ));
    }
    for (tickets, batch, quantity) in [(1, 1, 1), (3, 2, 2), (3, 4, 3)] {
        let mut r = runner(false);
        r.set_race_plan(DailyRacePlan {
            difficulty: None,
            batch,
        });
        let obs = frame(SceneId::DailyRace, Some(tickets));
        let entry = TicketRace::Daily {
            kind: Money,
            difficulty: 2,
            quantity,
        };
        assert!(matches!(
            observe(&mut r, 1, obs, &[C::Race(Money)]),
            ActionIntent::Tap { .. }
        ));
        let levels = [1, 2].map(|level| race(E::Difficulty { kind: Money, level }));
        assert!(matches!(
            observe(&mut r, 2, obs, &levels),
            ActionIntent::Tap { y: 1, .. }
        ));
        let disabled = DailyObservation {
            confirm_button: Some((2, 2)),
            ..obs
        };
        assert!(matches!(
            observe(&mut r, 3, disabled, &[]),
            ActionIntent::Wait { .. }
        ));
        if batch > 1 {
            assert!(matches!(
                observe(&mut r, 4, obs, &[race(E::ChooseQuantity(entry))]),
                ActionIntent::Tap { .. }
            ));
        }
        assert!(matches!(
            observe(&mut r, 5, obs, &[race(E::TicketEntry(entry))]),
            ActionIntent::Tap { .. }
        ));
        // The list's own counter is the receipt. A reward page alone proves nothing.
        let reward = [race(E::Reward(entry))];
        observe(&mut r, 6, obs, &reward);
        assert_eq!(r.progress()[0].status, Status::Active);
        let interruption = frame(SceneId::SystemModal, None);
        observe(&mut r, 7, interruption, &[]);
        let left = tickets - quantity;
        let after = frame(SceneId::DailyRace, Some(left));
        let next = observe(&mut r, 8, after, &[C::Race(Money)]);
        if left == 0 {
            assert_eq!(r.progress()[0].status, Status::Completed);
        } else {
            assert!(matches!(next, ActionIntent::Tap { .. }));
            assert_eq!(r.progress()[0].status, Status::Active);
        }
    }
}

#[test]
fn legend_challenger_and_runner() {
    use C::RaceEvidence as legend;
    let obs = frame(SceneId::LegendRace, Some(1));
    let mut closed = runner(true);
    observe(
        &mut closed,
        1,
        obs,
        &[legend(E::LegendClosed { limited: false })],
    );
    assert!(matches!(
        closed.progress()[0].status,
        Status::Deferred { .. }
    ));
    let mut done = runner(true);
    observe(
        &mut done,
        1,
        obs,
        &[legend(E::LegendDone {
            slot: 7,
            limited: false,
        })],
    );
    assert_eq!(done.progress()[0].status, Status::Completed);

    for empty in [true, false] {
        let mut r = runner(true);
        let first = [legend(E::Challengers {
            page: 1,
            limited: false,
            last: false,
        })];
        assert!(matches!(
            observe(&mut r, 1, obs, &first),
            ActionIntent::Swipe { .. }
        ));
        assert!(matches!(
            observe(&mut r, 2, obs, &first),
            ActionIntent::Wait { .. }
        ));
        let last = [
            legend(E::Challengers {
                page: 2,
                limited: false,
                last: true,
            }),
            C::Legend {
                slot: 7,
                limited: false,
            },
        ];
        assert!(matches!(
            observe(&mut r, 3, obs, &last),
            ActionIntent::Tap { y: 1, .. }
        ));
        let unfiltered = legend(E::Runners {
            slot: 7,
            limited: false,
            eligible_only: false,
        });
        let eligible = legend(E::Runners {
            slot: 7,
            limited: false,
            eligible_only: true,
        });
        assert!(matches!(
            observe(&mut r, 4, obs, &[unfiltered, legend(E::Runner(44))]),
            ActionIntent::Wait { .. }
        ));
        assert!(matches!(
            observe(&mut r, 5, obs, &[unfiltered, legend(E::FilterEligible)]),
            ActionIntent::Tap { y: 1, .. }
        ));
        if empty {
            observe(&mut r, 6, obs, &[eligible, legend(E::EmptyRoster)]);
            assert!(matches!(r.progress()[0].status, Status::Unavailable { .. }));
            continue;
        }
        assert!(matches!(
            observe(&mut r, 6, obs, &[eligible, legend(E::Runner(44))]),
            ActionIntent::Tap { y: 1, .. }
        ));
        let entry = |runner| TicketRace::Legend {
            slot: 7,
            limited: false,
            runner,
        };
        assert!(matches!(
            observe(&mut r, 7, obs, &[legend(E::TicketEntry(entry(7)))]),
            ActionIntent::Wait { .. }
        ));
        assert!(matches!(
            observe(&mut r, 8, obs, &[legend(E::TicketEntry(entry(44)))]),
            ActionIntent::Tap { .. }
        ));
        let after = frame(SceneId::LegendRace, Some(0));
        observe(&mut r, 9, after, &[legend(E::Reward(entry(7)))]);
        assert_eq!(r.progress()[0].status, Status::Active);
        observe(&mut r, 10, after, &[legend(E::Reward(entry(44)))]);
        assert_eq!(r.progress()[0].status, Status::Completed);
    }
}

#[test]
fn sort_waits_for_readback() {
    let mut sort = LegendRunnerSortController::new(1);
    sort.arm_for_opponent_entry(LegendRunnerSort::EvaluationDesc);
    let mut view = LegendSortObservation {
        on_runner_select: true,
        ..Default::default()
    };
    assert!(matches!(
        sort.step_at(0, &view),
        Sort::Act(ActionIntent::Wait { .. })
    ));
    view.sort_button = Some((1, 1));
    for t in 1..=2 {
        assert!(matches!(
            sort.step_at(t, &view),
            Sort::Act(ActionIntent::Tap { .. })
        ));
    }
    assert_eq!(sort.phase(), LegendSortPhase::OpeningModal { retries: 0 });
    sort.note_dispatched();
    assert_eq!(sort.phase(), LegendSortPhase::OpeningModal { retries: 1 });
    view.frame_id = 1;
    view.modal_open = true;
    view.evaluation_selected = true;
    view.modal_confirm_button = Some((2, 1));
    assert!(matches!(
        sort.step_at(3, &view),
        Sort::Act(ActionIntent::Tap { x: 2, .. })
    ));
    sort.note_dispatched();
    view.frame_id = 2;
    view.modal_open = false;
    view.current_order = SortOrder::Ascending;
    view.order_toggle_button = Some((3, 1));
    assert!(matches!(
        sort.step_at(4, &view),
        Sort::Act(ActionIntent::Tap { x: 3, .. })
    ));
    sort.note_dispatched();
    view.frame_id = 3;
    assert!(matches!(
        sort.step_at(5, &view),
        Sort::Act(ActionIntent::Wait { .. })
    ));
    view.current_order = SortOrder::Unknown;
    assert!(matches!(
        sort.step_at(6, &view),
        Sort::Act(ActionIntent::Wait { .. })
    ));
    assert!(matches!(
        sort.clone().step_at(10_000, &view),
        Sort::Failed(_)
    ));
    view.current_order = SortOrder::Descending;
    assert_eq!(sort.step_at(7, &view), Sort::ReadyToPickRunner);
}

fn list(open: &[u8], locked: &[u8], top: bool, bottom: bool) -> Vec<C> {
    let open = open.iter().map(|&level| E::Difficulty { kind: Money, level });
    let locked = locked.iter().map(|&level| E::Locked { kind: Money, level });
    open.chain(locked).chain([E::List { top, bottom }]).map(C::RaceEvidence).collect()
}

/// The tap or swipe on each page of the list, half a second apart.
fn search(difficulty: Option<u8>, start: u64, pages: &[Vec<C>]) -> (DailyRunner, Vec<String>) {
    let mut r = runner(false);
    r.set_race_plan(DailyRacePlan { difficulty, batch: 10 });
    let mut made = Vec::new();
    for (i, page) in (0u64..).zip(pages) {
        made.push(match observe(&mut r, start + i * 500, frame(SceneId::DailyRace, Some(3)), page) {
            ActionIntent::Tap { y, .. } => format!("row {y}"),
            ActionIntent::Swipe { y1, y2, .. } => if y1 > y2 { "down" } else { "up" }.into(),
            _ => "wait".into(),
        });
    }
    (r, made)
}

#[test]
fn the_wanted_difficulty_is_scrolled_into_view_from_either_end() {
    let (top, bottom) = (|| list(&[4, 3], &[], true, false), || list(&[2, 1], &[], false, true));
    for (want, pages, made) in [
        (Some(1), vec![top(), bottom()], ["down", "row 1"]),
        (Some(2), vec![top(), bottom()], ["down", "row 0"]),
        (Some(3), vec![bottom(), top()], ["up", "row 1"]),
        (None, vec![bottom(), top()], ["up", "row 0"]),
    ] {
        assert_eq!(search(want, 0, &pages).1, made, "{want:?}");
    }
    // Without a readable scrollbar the rows in sight are used, as before.
    let bare = vec![C::RaceEvidence(E::Difficulty { kind: Money, level: 3 })];
    assert_eq!(search(None, 0, std::slice::from_ref(&bare)).1, ["row 0"]);
    assert_eq!(search(Some(1), 0, &[bare]).1, ["wait"]);
}

#[test]
fn a_difficulty_that_cannot_be_entered_ends_only_this_task() {
    let locked = || list(&[], &[4, 3], true, false);
    let missing = || list(&[2], &[], false, true);
    for (want, page, detail) in [
        (3, locked(), "daily difficulty locked"),
        (1, missing(), "daily difficulty missing"),
    ] {
        let (r, made) = search(Some(want), 0, &vec![page.clone(); 20]);
        assert!(made.iter().all(|m| m == "wait"));
        assert_eq!(r.progress()[0].status, Status::Active);
        let (r, _) = search(Some(want), 0, &vec![page; 21]);
        assert!(matches!(&r.progress()[0].status, Status::Unavailable { reason } if reason == detail));
    }
}

#[test]
fn the_hardest_open_race_is_found_below_locked_ones() {
    let mut pages = vec![list(&[], &[4, 3], true, false); 21];
    pages.push(list(&[2, 1], &[], false, true));
    let (_, made) = search(None, 0, &pages);
    // The rows can look locked while the list fades in.
    assert!(made[..20].iter().all(|m| m == "wait"), "{made:?}");
    assert_eq!(made[20..], ["down", "row 0"]);
}
