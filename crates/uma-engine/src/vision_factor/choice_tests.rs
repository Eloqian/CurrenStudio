use super::*;
use uma_vision::ObservedFactorRow;

pub(super) fn catalog() -> uma_brain::GameCatalog {
    uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap().catalog
}

fn rows(names: &[(&str, u8)]) -> Vec<ObservedFactorRow> {
    names.iter().map(|(name, stars)| ObservedFactorRow { name: (*name).into(), stars: *stars }).collect()
}

/// Two views of one list, the second scrolled to its end.
fn views(index: u8, blue: (u8, u8), white: &[(&str, u8)]) -> [ObservedFactorScreen; 2] {
    let scroll = Some(FactorScroll { from: (5, 99), to: (5, 30), duration_ms: 300 });
    let mut top = mk_roll(index, 2, blue, ("long", 2), &white[..white.len() - 1]);
    top.viewport = FactorViewport { at_top: Some(true), at_bottom: Some(false), scroll, ..Default::default() };
    let mut end = ObservedFactorScreen {
        white_factors: rows(&white[1..]), blue_stat: None, blue_stars: 0, red_tag: None, red_stars: 0, green_stars: 0,
        ..top.clone()
    };
    end.viewport.at_top = Some(false);
    end.viewport.at_bottom = Some(true);
    [top, end]
}

#[test]
fn the_chosen_roll_is_accepted_from_the_view_it_was_left_in() {
    let mut run = Replay::new();
    let [top, end] = views(0, (0, 3), &[("全国杯", 2), ("孤狼", 1), ("追击", 3)]);
    let [other_top, other_end] = views(1, (0, 1), &[("全国杯", 1), ("深呼吸", 2), ("登山家", 2)]);
    assert!(matches!(run.result(&top), ActionIntent::Swipe { .. }));
    assert!(matches!(run.result(&end), ActionIntent::Tap { x: 660, .. }));
    assert!(matches!(run.result(&other_top), ActionIntent::Swipe { .. }));
    assert!(matches!(run.result(&other_end), ActionIntent::Tap { x: 60, .. }));
    // The page keeps its scroll position.
    assert!(matches!(run.result(&end), ActionIntent::Tap { x: 360, reason, .. } if reason == "confirm vision factors"));
    assert_eq!(run.ctrl.observed[&0].white_factors.len(), 3);
}

#[test]
fn a_manually_selected_card_needs_a_matching_confirmation_and_the_end_of_the_list() {
    let mut card = mk_roll(2, 3, (1, 2), ("long", 3), &[("追击", 1)]);
    let mut confirm = card.clone();
    let read = |c: &ObservedFactorScreen, other: &ObservedFactorScreen| {
        VisionFactorCarouselController::follow_card(c, other, &Default::default())
    };
    assert_eq!(read(&card, &confirm).unwrap().chosen, 2);
    confirm.blue_stat = Some(0);
    assert!(read(&card, &confirm).is_none());
    card.viewport.at_bottom = None;
    assert!(read(&card, &card).is_none());
}

#[test]
fn following_a_long_list_requires_contiguous_rows_on_the_same_roll() {
    use VisionFactorCarouselController as Factors;
    let [top, end] = views(1, (0, 3), &[("全国杯", 2), ("孤狼", 1), ("追击", 3)]);
    let kept = |views: &[&ObservedFactorScreen]| {
        let mut last = None;
        for view in views { Factors::follow_view(&mut last, view, None); }
        Factors::follow_card(last.as_ref().unwrap(), &top, &Default::default())
    };
    let choice = kept(&[&top, &end, &end, &top]).unwrap();
    assert_eq!(choice.chosen, 1);
    assert_eq!(choice.rolls[0].factors.len(), 6);
    assert!(kept(&[&top]).is_none());
    assert!(kept(&[&end]).is_none());
    let gap = ObservedFactorScreen { white_factors: rows(&[("追击", 3)]), ..end.clone() };
    let switched = ObservedFactorScreen { carousel_index: Some(0), ..end.clone() };
    let rolled = ObservedFactorScreen { reroll_remaining: Some(1), ..end.clone() };
    for other in [&gap, &switched, &rolled] {
        assert!(kept(&[&top, other]).is_none());
    }
}

#[test]
fn compared_rolls_are_published_once_with_the_points_of_every_factor() {
    let mut run = Replay::new();
    run.cfg.factor_targets.white_weights.insert("追击".into(), 100);
    let mut first = mk_roll(0, 2, (0, 1), ("long", 1), &[("宝家纪念", 2), ("逆时针", 1)]);
    first.carousel_title = Some("新因子1".into());
    let second = mk_roll(1, 2, (0, 1), ("long", 1), &[("追击", 3)]);
    let catalog = catalog();
    let mut step = |roll: &ObservedFactorScreen| {
        run.frame += 1;
        let mut scr = screen(SceneId::FactorResult);
        scr.frame_id = run.frame;
        let ctx = ScenarioContext::new(&run.game, &scr, &run.cfg, run.frame * 10);
        let controls = ObservedControls { factor_screen: Some(roll.clone()), ..Default::default() };
        let (intent, _) = run.ctrl.drive(&mut run.router, &ctx, &controls, Some(&catalog), run.frame * 10).unwrap();
        run.ctrl.note_dispatched(run.frame, run.frame * 10, &intent);
        (intent, run.ctrl.take_choice())
    };
    assert!(step(&first).1.is_none());
    let (intent, choice) = step(&second);
    assert!(matches!(intent, ActionIntent::Tap { x: 360, .. }));
    let choice = choice.unwrap();
    assert_eq!(choice.chosen, 1);
    assert_eq!(choice.rolls[0].title.as_deref(), Some("新因子1"));
    let points: Vec<_> = choice.rolls[0].factors.iter().map(|f| (f.name.as_str(), f.points)).collect();
    assert_eq!(points, [("speed", 20.0), ("long", 10.0), ("unique", 8.0), ("宝冢纪念", 10.0), ("逆时针○", 10.0)]);
    assert_eq!((choice.rolls[0].total, choice.rolls[1].total), (58.0, 138.0));
    assert!(step(&second).1.is_none());
    assert!(run.ctrl.accepted_rolls().is_empty());
    let confirm = ActionIntent::Tap { x: 1, y: 1, reason: "confirm selected factors".into() };
    run.ctrl.note_dispatched(run.frame, run.frame * 10, &confirm);
    assert_eq!(run.ctrl.accepted_choice().unwrap().chosen, 1);
    // A missing arrow can leave the lower-scoring card under the final dialog.
    run.ctrl.last_idx = Some(0);
    assert_eq!(run.ctrl.accepted_choice().unwrap().chosen, 0);
    assert_eq!(run.ctrl.choice.as_ref().unwrap().chosen, 1);
    run.ctrl.last_idx = Some(1);
    let rolls: Vec<_> = run.ctrl.accepted_rolls().iter().map(|r| (r.factors.carousel_title.clone(), r.score)).collect();
    assert_eq!(rolls, [(None, Some(138.0)), (Some("新因子1".into()), Some(58.0))]);
}

#[test]
fn independent_green_stars_change_the_carousel_destination_and_follow_score() {
    let first = ObservedFactorScreen {
        green_stars: 3, ..mk_roll(0, 2, (0, 1), ("long", 1), &[("追击", 1)])
    };
    let second = ObservedFactorScreen {
        green_stars: 1, ..mk_roll(1, 2, (0, 1), ("long", 1), &[("追击", 3)])
    };
    for (green, chosen, button, total) in [([0, 0, 100], 0, 60, 85.), ([100; 3], 1, 360, 100.)] {
        let mut run = Replay::new();
        let t = &mut run.cfg.factor_targets;
        t.green_weight = 40;
        t.star_percent.green = green;
        t.white_weights.insert("追击".into(), 30);
        taps(&run.result(&first), 660);
        taps(&run.result(&second), button);
        let choice = run.ctrl.take_choice().unwrap();
        assert_eq!(choice.chosen, chosen);
        assert_eq!(choice.rolls[chosen as usize].total, total);
        let kept = if chosen == 0 { &first } else { &second };
        let follow = VisionFactorCarouselController::follow_card(kept, kept, &run.cfg.factor_targets).unwrap();
        assert_eq!(follow.rolls[0].total, total);
    }
}

#[test]
fn a_white_factor_group_ends_the_paid_rerolls_only() {
    for (free, stars, expected) in [(true, 1, 210), (true, 2, 210), (false, 1, 210), (false, 2, 360)] {
        let mut run = Replay::for_tp(30);
        run.cfg.factor_targets.groups.push(uma_core::FactorConditionGroup {
            required_white_tags: vec!["逆时针○".into()], min_white_stars: 2, ..Default::default()
        });
        let mut card = offer();
        card.white_factors = rows(&[("全国杯", 3), ("逆时针○", stars)]);
        if !free {
            card = for_tp(card);
        }
        taps(&run.result(&card), expected);
    }
}

#[test]
fn a_hit_uses_up_the_free_rerolls_and_then_spends_no_tp() {
    for (first, expected) in [(3, 360), (2, 210)] {
        let mut run = Replay::for_tp(30);
        for left in [4, 3, 2] {
            let blue_stars = if left == 4 { first } else { 1 };
            taps(&run.result(&ObservedFactorScreen { blue_stars, reroll_remaining: Some(left), ..offer() }), 210);
            taps(&run.question(RerollCost::Tp(0)), 510);
        }
        // The page shows the last roll alone. The first one can still be chosen.
        let last = for_tp(ObservedFactorScreen { blue_stars: 1, reroll_remaining: Some(1), ..offer() });
        taps(&run.result(&last), expected);
        if expected == 210 {
            continue;
        }
        // An unread price does not get around it.
        taps(&Replay { ctrl: Default::default(), ..run }.result(&unpriced(last)), 210);
    }
}

#[test]
fn a_tap_the_page_never_answered_is_sent_again() {
    let next = ObservedFactorScreen { continue_tap: Some((361, 1183)), ..Default::default() };
    let first = mk_roll(0, 2, (0, 1), ("long", 1), &[("全国杯", 1)]);
    for (page, x) in [(offer(), 210), (card(), 360), (next, 361), (first, 660)] {
        let mut run = Replay::new();
        assert!(matches!(run.result(&page), ActionIntent::Tap { x: at, .. } if at == x));
        assert!(matches!(run.result(&page), ActionIntent::Wait { .. }));
        run.frame += 300;
        assert!(matches!(run.result(&page), ActionIntent::Tap { x: at, .. } if at == x), "{x}");
        assert!(matches!(run.result(&page), ActionIntent::Wait { .. }));
    }
}

#[test]
fn rows_of_the_last_roll_are_not_taken_for_the_next_one() {
    let mut run = Replay::new();
    let first = mk_roll(0, 2, (0, 3), ("long", 1), &[("全国杯", 1)]);
    let second = mk_roll(1, 2, (0, 1), ("long", 1), &[("追击", 1)]);
    assert!(matches!(run.result(&first), ActionIntent::Tap { x: 660, .. }));
    // Recorded: the dots already mark the next roll while the old list is still there.
    let early = ObservedFactorScreen { carousel_index: Some(1), ..first.clone() };
    assert!(matches!(run.result(&early), ActionIntent::Wait { .. }));
    assert!(matches!(run.result(&second), ActionIntent::Tap { x: 60, .. }));
    assert_eq!(run.ctrl.observed[&1].blue_stars, 1);
}

#[test]
fn a_restart_over_an_open_dialog_leaves_nothing_to_wait_for() {
    // The question of a reroll was open and unread when the game was restarted.
    let mut run = Replay::new();
    assert!(matches!(run.result(&offer()), ActionIntent::Tap { x: 210, .. }));
    run.frame += 6_000;
    run.step(SceneId::TitleStart, None);
    assert!(matches!(run.result(&offer()), ActionIntent::Tap { x: 210, .. }));
    // The choice was accepted, but the game never took it.
    let mut run = Replay::new();
    taps(&run.result(&card()), 360);
    taps(&run.step(SceneId::FactorConfirm, None), 20);
    waits(&run.result(&card()));
    run.frame += 6_000;
    run.step(SceneId::TitleStart, None);
    taps(&run.result(&card()), 360);
}

#[test]
fn any_two_white_names_keep_their_own_group() {
    // Far more names than a career shows, in lists of a usual length.
    let names: Vec<String> = (0..400).map(|i| format!("因子{i}号")).collect();
    let rolls = names.chunks(20).enumerate().map(|(i, part)| {
        let white: Vec<_> = part.iter().map(|n| (n.as_str(), 1)).collect();
        (i as u8, mk_roll(i as u8, 20, (0, 1), ("long", 1), &white))
    }).collect();
    let ranked = scoring::rank(&rolls, &FactorTargetConfig::default());
    assert!(ranked.iter().all(|roll| roll.factors.len() == 23));
}
