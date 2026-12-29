use super::*;
use uma_vision::factor_scan::FactorScroll;

struct Replay {
    ctrl: VisionFactorCarouselController,
    router: ScenarioRouter,
    game: crate::CommittedSnapshot,
    cfg: AppConfig,
    /// Ten milliseconds a picture.
    frame: u64,
}

const PATIENCE: u64 = ANSWER_MS / 10;

impl Replay {
    fn new() -> Self {
        Self {
            ctrl: Default::default(),
            router: ScenarioRouter::new(Default::default(), crate::Watchdog::new(5000, 20000, 60000, 0)),
            game: crate::StateCommitter::new("test", StateSource::Vision)
                .commit(proposal("factor"))
                .unwrap(),
            cfg: AppConfig { policy: uma_core::CultivationPolicy { allow_free_factor_reroll: true, ..Default::default() }, ..Default::default() },
            frame: 0,
        }
    }

    /// A career that may also pay TP for a reroll.
    fn for_tp(limit: u32) -> Self {
        let mut run = Self::new();
        run.cfg.factor_targets.max_tp_per_reroll = Some(limit);
        run
    }

    fn show(&mut self, scene: SceneId, controls: &ObservedControls) -> ActionIntent {
        self.frame += 1;
        let mut scr = screen(scene);
        scr.frame_id = self.frame;
        let ctx = ScenarioContext::new(&self.game, &scr, &self.cfg, self.frame * 10);
        let intent = factor_step(&mut self.ctrl, &mut self.router, ctx, controls);
        self.ctrl.note_dispatched(self.frame, self.frame * 10, &intent);
        intent
    }

    /// The factor page, or the question that ends the career with the card it names.
    fn step(&mut self, scene: SceneId, roll: Option<ObservedFactorScreen>) -> ActionIntent {
        self.show(scene, &ObservedControls {
            factor_screen: roll,
            factor_modal: (scene == SceneId::FactorConfirm)
                .then_some(Modal::FactorConfirmAccept { tap: (20, 40), cancel: (9, 40), tag: 4 }),
            ..Default::default()
        })
    }

    fn result(&mut self, roll: &ObservedFactorScreen) -> ActionIntent {
        self.step(SceneId::FactorResult, Some(roll.clone()))
    }

    /// The question before a reroll. Accepted at 510, left at 200.
    fn question(&mut self, cost: RerollCost) -> ActionIntent {
        self.show(SceneId::FactorConfirm, &ObservedControls {
            factor_modal: Some(Modal::FactorConfirmReroll { tap: (510, 835), cancel: (200, 835), cost, tag: 3 }),
            ..Default::default()
        })
    }
}

#[track_caller]
fn taps(intent: &ActionIntent, at: i32) {
    assert!(matches!(intent, ActionIntent::Tap { x, .. } if *x == at), "{at}: {intent:?}");
}

#[track_caller]
fn waits(intent: &ActionIntent) {
    assert!(matches!(intent, ActionIntent::Wait { .. }), "{intent:?}");
}

fn offer() -> ObservedFactorScreen {
    let mut roll = mk_roll(0, 1, (1, 2), ("mile", 2), &[]);
    roll.carousel_index = None;
    roll.carousel_count = None;
    roll.reroll_tap = Some((210, 900));
    roll.reroll_remaining = Some(1);
    roll.reroll_free = true;
    roll
}

fn for_tp(page: ObservedFactorScreen) -> ObservedFactorScreen {
    ObservedFactorScreen { reroll_free: false, reroll_tp: Some(30), ..page }
}

fn unpriced(page: ObservedFactorScreen) -> ObservedFactorScreen {
    ObservedFactorScreen { reroll_free: false, reroll_tp: None, ..page }
}

/// The page of a single roll without an offer.
fn card() -> ObservedFactorScreen {
    ObservedFactorScreen { reroll_tap: None, reroll_remaining: None, reroll_free: false, ..offer() }
}

/// 25 December: the first card had a row that could not be read, and the session ended with three
/// free rerolls left. Every roll is compared later, so a free one is asked for unread.
#[test]
fn a_free_reroll_is_asked_for_without_reading_the_card() {
    let mut run = Replay::new();
    let mut page = ObservedFactorScreen { unreadable_row: true, blue_stat: None, ..offer() };
    page.viewport = FactorViewport { at_top: Some(true), at_bottom: Some(false), ..Default::default() };
    taps(&run.result(&page), 210);
    // Not while the player keeps them, and not before a hit could end the rerolls for TP.
    let mut run = Replay::new();
    run.cfg.policy.allow_free_factor_reroll = false;
    taps(&run.result(&offer()), 360);
    waits(&Replay::for_tp(30).result(&page));
}

#[test]
fn an_unread_row_costs_its_points_and_never_the_career() {
    for count in [None, Some(2)] {
        for defect in 0..6 {
            let mut roll = card();
            (roll.carousel_count, roll.carousel_index) = (count, count.map(|_| 0));
            match defect {
                0 => roll.unreadable_row = true,
                1 => roll.blue_stat = None,
                2 => roll.red_tag = None,
                3 => (roll.blue_stars, roll.unreadable_row) = (0, true),
                4 => (roll.red_stars, roll.unreadable_row) = (0, true),
                _ => {
                    roll.white_factors.push(ObservedFactorRow { name: "全国杯".into(), stars: 0 });
                    roll.unreadable_row = true;
                }
            }
            // A page that slides in reads like this too, so it is looked at again first.
            let next = if count.is_some() { 660 } else { 360 };
            let mut settled = Replay::new();
            waits(&settled.result(&roll));
            let whole = ObservedFactorScreen { carousel_count: count, carousel_index: count.map(|_| 0), ..card() };
            taps(&settled.result(&whole), next);
            assert_eq!(settled.ctrl.observed[&0].blue_stat, Some(1));
            assert!(!settled.ctrl.observed[&0].unreadable_row);
            let mut run = Replay::new();
            waits(&run.result(&roll));
            run.frame += PATIENCE;
            taps(&run.result(&roll), next);
            assert_eq!(run.ctrl.observed[&0].unreadable_row, roll.unreadable_row);
            if count.is_some() {
                // The other card can be compared, so it wins whenever this one cannot.
                let intent = run.result(&mk_roll(1, 2, (0, 1), ("mile", 1), &[]));
                taps(&intent, if matches!(defect, 0 | 5) { 60 } else { 360 });
            }
        }
    }
}

#[test]
fn a_card_that_was_read_is_not_read_again() {
    let mut run = Replay::new();
    let first = mk_roll(0, 2, (0, 3), ("mile", 2), &[("全国杯", 2)]);
    taps(&run.result(&first), 660);
    taps(&run.result(&mk_roll(1, 2, (0, 1), ("mile", 1), &[])), 60);
    // Back on it the stars read differently, and the list has stayed where it was left.
    let mut again = mk_roll(0, 2, (0, 2), ("mile", 2), &[]);
    again.viewport = FactorViewport { at_top: Some(false), ..Default::default() };
    again.unreadable_row = true;
    taps(&run.result(&again), 360);
    assert_eq!(run.ctrl.observed[&0].blue_stars, 3);
}

#[test]
fn carousel_winner_uses_normalized_targets_and_leaves_offers_for_jewels_alone() {
    let mut run = Replay::for_tp(30);
    let cfg = &mut run.cfg.factor_targets;
    cfg.stop_on_target_3star = true;
    cfg.groups.push(uma_core::FactorConditionGroup {
        min_blue_stars: 3,
        red_tags: vec!["32".into()],
        required_white_tags: vec!["target".into()],
        ..Default::default()
    });
    let mut first = mk_roll(0, 2, (0, 3), ("mile", 3), &[]);
    first.reroll_remaining = Some(1);
    let mut winner = mk_roll(1, 2, (2, 3), ("MILE", 2), &[(" Target★ ", 1), ("ura", 1)]);
    winner.reroll_remaining = Some(1);
    winner.reroll_tap = Some((100, 70));
    winner.reroll_carrots = Some(30);
    taps(&run.result(&first), 660);
    taps(&run.result(&winner), 360);
}

/// A list as it is seen from top to bottom, two rows at a time.
fn views() -> [ObservedFactorScreen; 3] {
    let scroll = Some(FactorScroll { from: (5, 99), to: (5, 30), duration_ms: 300 });
    let mut top = mk_roll(1, 2, (2, 1), ("mile", 1), &[("a", 1), ("b", 2)]);
    top.viewport = FactorViewport { at_top: Some(true), at_bottom: Some(false), scroll, ..Default::default() };
    let below = |rows: &[(&str, u8)], at_bottom| {
        let mut view = mk_roll(1, 2, (2, 1), ("mile", 1), rows);
        (view.blue_stat, view.blue_stars, view.red_tag, view.red_stars, view.green_stars) = (None, 0, None, 0, 0);
        view.viewport = FactorViewport { at_top: Some(false), at_bottom: Some(at_bottom), scroll, ..Default::default() };
        view
    };
    [top, below(&[("b", 2), ("c", 1)], false), below(&[("c", 1), ("d", 3)], true)]
}

#[track_caller]
fn swipes(read: Result<ObservedFactorScreen, ActionIntent>, from: i32) {
    assert!(matches!(read, Err(ActionIntent::Swipe { y1, .. }) if y1 == from), "{read:?}");
}

#[track_caller]
fn is_awaited(read: Result<ObservedFactorScreen, ActionIntent>) {
    assert!(matches!(read, Err(ActionIntent::Wait { .. })), "{read:?}");
}

#[test]
fn a_list_is_read_from_its_start_to_its_end() {
    let [top, middle, end] = views();
    let mut list = Coverage::default();
    // Folded, the page shows a button instead of the rest.
    let folded = ObservedFactorScreen { viewport: FactorViewport { expand_tap: Some((5, 6)), ..top.viewport }, ..top.clone() };
    assert!(matches!(list.read(1, &folded, false), Err(ActionIntent::Tap { x: 5, .. })));
    is_awaited(list.read(1, &folded, false));
    swipes(list.read(1, &top, false), 99);
    is_awaited(list.read(1, &top, false));
    swipes(list.read(1, &middle, false), 99);
    let card = list.read(1, &end, false).unwrap();
    assert_eq!((card.blue_stat, card.red_stars, card.green_stars), (Some(2), 1, 2));
    assert_eq!(card.white_factors.iter().map(|row| row.name.as_str()).collect::<String>(), "abcd");

    // An earlier session left it scrolled. While it springs back, the first rows are cut.
    swipes(list.read(0, &end, false), 30);
    is_awaited(list.read(0, &end, false));
    let springing = ObservedFactorScreen { blue_stat: None, ..top.clone() };
    is_awaited(list.read(0, &springing, false));
    swipes(list.read(0, &top, false), 99);
    // Another card starts over.
    swipes(list.read(1, &end, false), 30);
}

#[test]
fn a_list_that_does_not_move_is_taken_as_it_is_after_one_repeat() {
    let [top, middle, _] = views();
    for view in [&top, &middle] {
        let from = if view.viewport.at_top == Some(true) { 99 } else { 30 };
        let mut list = Coverage::default();
        swipes(list.read(1, view, false), from);
        is_awaited(list.read(1, view, false));
        swipes(list.read(1, view, true), from);
        is_awaited(list.read(1, view, false));
        assert_eq!(list.read(1, view, true).unwrap().white_factors.len(), 2);
    }
    // Neither a scroll bar nor a place to swipe.
    let blind = ObservedFactorScreen { viewport: Default::default(), ..top };
    let mut list = Coverage::default();
    is_awaited(list.read(1, &blind, false));
    assert!(list.read(1, &blind, true).is_ok());
}

/// 22 December: "factor card changed during scroll" and "unreadable factor candidate" ended three careers.
#[test]
fn views_that_do_not_fit_together_still_make_a_card() {
    let [top, middle, mut end] = views();
    let mut list = Coverage::default();
    swipes(list.read(1, &top, false), 99);
    let blurred = ObservedFactorScreen { unreadable_row: true, white_factors: vec![], ..middle };
    is_awaited(list.read(1, &blurred, false));
    // It stays unread, so the way goes on. The next view shares no row with the first.
    swipes(list.read(1, &blurred, true), 99);
    end.white_factors.push(ObservedFactorRow { name: "a".into(), stars: 3 });
    let card = list.read(1, &end, false).unwrap();
    let rows: Vec<_> = card.white_factors.iter().map(|row| (row.name.as_str(), row.stars)).collect();
    assert_eq!(rows, [("a", 1), ("b", 2), ("c", 1), ("d", 3)]);
    assert!(card.unreadable_row);
    // The first picture was still the last card. Its rows do not stay in this one.
    let mut list = Coverage::default();
    let old = ObservedFactorScreen { blue_stars: 3, white_factors: vec![ObservedFactorRow { name: "z".into(), stars: 1 }], ..top.clone() };
    swipes(list.read(1, &old, false), 99);
    swipes(list.read(1, &top, false), 99);
    let card = list.read(1, &end, false).unwrap();
    assert_eq!((card.blue_stars, card.white_factors.iter().any(|row| row.name == "z")), (1, false));
}

#[test]
fn continue_is_navigation_and_only_a_dispatched_winner_can_be_accepted() {
    let mut run = Replay::new();
    let next = ObservedFactorScreen {
        continue_tap: Some((9, 8)),
        ..Default::default()
    };
    taps(&run.result(&next), 9);
    waits(&run.result(&next));
    let first = mk_roll(0, 2, (0, 3), ("mile", 2), &[]);
    let second = mk_roll(1, 2, (0, 1), ("mile", 1), &[]);
    taps(&run.result(&first), 660);
    waits(&run.result(&first));
    run.frame += PATIENCE;
    taps(&run.result(&first), 660);
    taps(&run.result(&second), 60);
    taps(&run.result(&first), 360);
    waits(&run.result(&first));
    assert!(run.ctrl.accepted_index().is_none());
    taps(&run.step(SceneId::FactorConfirm, Some(first)), 20);
    assert_eq!(run.ctrl.accepted_index(), Some(0));
    waits(&run.step(SceneId::FactorConfirm, None));
}

#[test]
fn the_cards_left_over_are_still_visited_when_a_tap_turned_two() {
    let mut run = Replay::new();
    taps(&run.result(&mk_roll(0, 3, (0, 3), ("mile", 2), &[])), 660);
    taps(&run.result(&mk_roll(2, 3, (0, 1), ("mile", 1), &[])), 60);
    taps(&run.result(&mk_roll(1, 3, (0, 2), ("mile", 1), &[])), 60);
    taps(&run.result(&mk_roll(0, 3, (0, 3), ("mile", 2), &[])), 360);
    // Another number of cards is another comparison.
    let mut run = Replay::new();
    taps(&run.result(&mk_roll(0, 2, (0, 3), ("mile", 2), &[])), 660);
    taps(&run.result(&mk_roll(1, 3, (0, 1), ("mile", 1), &[])), 60);
}

/// The dots or an arrow stay unread: the card on screen is kept instead of a pause.
#[test]
fn a_page_that_cannot_be_turned_is_left_with_the_card_on_screen() {
    let blind = ObservedFactorScreen { carousel_index: None, ..mk_roll(0, 3, (0, 3), ("mile", 2), &[]) };
    let stuck = ObservedFactorScreen { carousel_next_tap: None, ..mk_roll(0, 3, (0, 3), ("mile", 2), &[]) };
    for page in [blind, stuck] {
        let mut run = Replay::new();
        waits(&run.result(&page));
        run.frame += PATIENCE;
        taps(&run.result(&page), 360);
        taps(&run.step(SceneId::FactorConfirm, None), 20);
    }
}

#[test]
fn a_question_that_names_other_factors_is_left_once_and_then_answered() {
    let named = |blue_stars| ObservedFactorScreen { blue_stat: Some(1), blue_stars, ..Default::default() };
    let mut run = Replay::new();
    taps(&run.result(&card()), 360);
    taps(&run.step(SceneId::FactorConfirm, Some(named(3))), 9);
    waits(&run.step(SceneId::FactorConfirm, Some(named(3))));
    assert!(run.ctrl.observed.is_empty(), "the cards are read again");
    // The comparison ends at the same card, so the question was misread.
    taps(&run.result(&card()), 360);
    taps(&run.step(SceneId::FactorConfirm, Some(named(3))), 20);
    assert!(run.ctrl.accepted_career().is_some());
    assert!(run.ctrl.accepted_choice().is_none(), "the game can finish without a trustworthy choice");
    for shown in [None, Some(named(2)), Some(ObservedFactorScreen { unreadable_row: true, ..named(3) }), Some(Default::default())] {
        let mut run = Replay::new();
        taps(&run.result(&card()), 360);
        taps(&run.step(SceneId::FactorConfirm, shown), 20);
    }
    // Left open by an earlier session: nobody has compared its card.
    taps(&Replay::new().step(SceneId::FactorConfirm, Some(named(2))), 9);
}

#[path = "cn.rs"]
mod cn;
#[path = "choice_tests.rs"]
mod choice_tests;
#[path = "recorded_rolls.rs"]
mod recorded_rolls;
