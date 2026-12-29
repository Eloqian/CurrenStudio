use super::*;

fn dated() -> Replay {
    let mut r = Replay::new();
    r.game.scenario = ScenarioKind::Uaf;
    r.catalog.set_races_for_test(
        [(10, "alpha", vec![36, 60]), (11, "beta", vec![36, 60]), (12, "gamma", vec![37])]
            .into_iter()
            .map(|(id, name, turns)| uma_brain::CatalogRaceCourse {
                id, name: name.into(), grade: "G1".into(), surface: "turf".into(),
                distance: 1600, required_fans: 5000, turns, ..Default::default()
            })
            .collect(),
    );
    r.cfg.races.target_races_by_turn = [(36, 11), (60, 10)].into();
    r.cfg.races.min_surface_aptitude_grade = Some('D');
    r.cfg.races.min_distance_aptitude_grade = Some('C');
    r.cfg.races.allow_consecutive = Some(true);
    r
}

fn graded(name: &str, surface: char, distance: char) -> ObservedRaceCard {
    ObservedRaceCard {
        surface_grade: Some(surface), distance_grade: Some(distance), ..card(name)
    }
}

fn confirmed_skip(r: &mut Replay, list: ObservedRaceList) {
    r.swipe(list.clone(), false);
    r.swipe(list.clone(), true);
    let back = r.list(list);
    assert_eq!(back, tap((80, 1210), "exit race list: no eligible race"));
    assert!(!r.ctrl.is_turn_skipped("scan", r.game.turn));
    r.send(&back);
    assert!(r.ctrl.is_turn_skipped("scan", r.game.turn));
}

#[test]
fn same_day_selects_and_registers_only_the_dated_offer() {
    let mut r = dated();
    r.cfg.races.enable_optional_g1 = false;
    r.cfg.races.enable_fan_farming = false;
    let mut alpha = graded("alpha", 'S', 'S');
    alpha.is_reserved = true;
    let mut beta = graded("beta", 'D', 'C');
    beta.tap_center = (320, 938);
    let select = r.list(mk_list(vec![alpha.clone(), beta.clone()], false));
    assert_eq!(select, tap(beta.tap_center, "select planned race"));
    r.send(&select);
    beta.is_selected = true;
    let enter = r.list(mk_list(vec![alpha, beta], false));
    assert_eq!(enter, tap((360, 1080), "enter planned race"));
    r.send(&enter);
    assert_eq!(r.ctrl.active_entered_race(&r.game), Some((11, Some(ObservedRaceGrade::G1))));
    let modal = RaceConfirmModal {
        kind: RaceConfirmKind::ConsecutiveWarning, premium_currency: false, course: None, displayed_title: Some("beta".into()),
        streak: Some(3), proceed: Some((4, 5)), cancel: Some((8, 9)),
    };
    let scr = screen(SceneId::SystemModal);
    let mut ctx = ScenarioContext::new(&r.game, &scr, &r.cfg, 0);
    r.ctrl.bind_live(&mut ctx, &ObservedControls::default());
    assert!(matches!(r.modal(modal.clone()), ActionIntent::Wait { .. }));
    assert_eq!(r.modal(modal), tap((4, 5), "confirm race registration"));
}

/// 24 December, 21:21:22: the page after the tap showed the planned card, but not its course line.
#[test]
fn an_unread_card_is_awaited_before_the_list_is_searched_further() {
    let mut r = dated();
    let list = mk_list(vec![graded("alpha", 'S', 'S'), graded("beta", 'S', 'S')], false);
    let select = r.list(list.clone());
    assert_eq!(select, tap((360, 800), "select planned race"));
    r.send(&select);
    let mut partial = mk_list(vec![graded("alpha", 'S', 'S')], false);
    partial.unread_card = true;
    let is_wait = |intent: &ActionIntent| matches!(intent, ActionIntent::Wait { reason, .. } if reason == "await readable race card");
    // The card comes back in the next picture.
    assert!(is_wait(&r.list(partial.clone())));
    let mut selected = list;
    selected.cards[1].is_selected = true;
    assert_eq!(r.list(selected), tap((360, 1080), "enter planned race"));
    // A card that stays unread holds each part of the list for three pictures only.
    for _ in 0..2 {
        for _ in 0..3 {
            assert!(is_wait(&r.list(partial.clone())));
        }
        let swipe = r.list(partial.clone());
        assert!(matches!(swipe, ActionIntent::Swipe { .. }), "{swipe:?}");
        r.send(&swipe);
    }
}

fn immediate_skip(r: &mut Replay, list: ObservedRaceList) {
    let back = r.list(list);
    assert_eq!(back, tap((80, 1210), "exit race list: no eligible race"));
    assert!(!r.ctrl.is_turn_skipped("scan", r.game.turn));
    r.send(&back);
    assert!(r.ctrl.is_turn_skipped("scan", r.game.turn));
}

#[test]
fn confirmed_insufficient_fans_or_either_aptitude_skips_immediately() {
    for (fans, surface, distance) in [
        (4999, 'S', 'S'), (5000, 'E', 'A'), (9000, 'A', 'D'),
    ] {
        let mut r = dated();
        let mut list = mk_list(vec![graded("alpha", 'S', 'S'), graded("beta", surface, distance)], false);
        list.current_fans = Some(fans);
        list.goal_fans_remaining = Some(100);
        immediate_skip(&mut r, list);
    }
}

#[test]
fn missing_or_wrong_date_target_cannot_fall_through_to_other_races() {
    let mut r = dated();
    let list = mk_list(vec![graded("alpha", 'S', 'S')], false);
    confirmed_skip(&mut r, list.clone());
    let mut r = dated();
    r.cfg.races.target_races_by_turn.insert(36, 12);
    confirmed_skip(&mut r, list.clone());
    let mut r = dated();
    r.cfg.races.target_races_by_turn.remove(&36);
    confirmed_skip(&mut r, list);
}

#[test]
fn mandatory_registration_precedes_dated_eligibility() {
    let mut r = dated();
    let mut goal = graded("alpha", 'G', 'G');
    goal.is_goal = true;
    goal.is_selected = true;
    let mut list = mk_list(vec![goal, graded("beta", 'S', 'S')], true);
    list.current_fans = None;
    let enter = r.list(list);
    assert_eq!(enter, tap((360, 1080), "enter goal race"));
    r.send(&enter);
    assert_eq!(r.ctrl.active_entered_race(&r.game), Some((10, Some(ObservedRaceGrade::G1))));
}

#[test]
fn unknown_fans_remain_unconfirmed_until_read() {
    let mut r = dated();
    let mut list = mk_list(vec![graded("beta", 'D', 'C')], false);
    list.current_fans = None;
    r.swipe(list.clone(), false);
    r.swipe(list.clone(), true);
    let wait = r.list(list.clone());
    assert!(matches!(wait, ActionIntent::Wait { .. }), "{wait:?}");
    assert!(!r.ctrl.is_turn_skipped("scan", 37));
    list.current_fans = Some(5000);
    assert_eq!(r.list(list), tap((360, 800), "select planned race"));
}

/// Live on 24 December the grades were lost and the list only showed two stars. The script
/// waited for grades that this page never shows.
#[test]
fn a_planned_race_is_run_unless_a_grade_is_known_to_be_too_low() {
    for (stars, distance, runs) in [(2, None, true), (1, None, true), (1, Some('D'), false)] {
        let mut r = dated();
        let mut row = card("beta");
        (row.aptitude_marks, row.distance_grade) = (Some(stars), distance);
        let list = mk_list(vec![row], false);
        if runs {
            assert_eq!(r.list(list), tap((360, 800), "select planned race"), "{stars}");
        } else {
            immediate_skip(&mut r, list);
        }
    }
}

#[test]
fn dated_offer_can_use_known_trainee_grades_and_rejects_an_unreadable_identity() {
    let r = dated();
    let ctx = OfferContext {
        current_fans: Some(5000),
        dated_target: r.catalog.race_by_id(11),
        dated_aptitudes: (Some(3), Some(4)),
        ..Default::default()
    };
    let read = |name| ScannedRaceEntry::read(&card(name), 37, Some(&r.catalog));
    let rows = [read("beta")];
    assert_eq!(choose_row(&rows, &r.cfg.races, &ctx).unwrap().unwrap().catalog_id, Some(11));
    let blurred = [read("?")];
    assert_eq!(choose_row(&blurred, &r.cfg.races, &ctx).unwrap_err(), OfferError::UnresolvedIdentity);
}

#[test]
fn a_restart_remembers_that_the_first_win_is_missing() {
    use crate::vision_uaf_state::{UafRaceResult, VisionUafHistory};
    let mut r = dated();
    let mut history = VisionUafHistory::default();
    let lobby = screen(SceneId::CultivationLobby);
    for (turn, rank, races) in [(12, 2, true), (17, 1, false)] {
        history.record_race(UafRaceResult { turn, entry: None, rank });
        let mut ctrl = VisionRaceController::default();
        ctrl.restore_uaf_race_history(&r.game, &history);
        let mut ctx = ScenarioContext::new(&r.game, &lobby, &r.cfg, 0);
        ctrl.bind_live(&mut ctx, &ObservedControls::default());
        assert_eq!(ctx.planned_race_turns, if races { vec![r.game.turn - 1] } else { vec![] });
        r.game.turn += 1;
    }
}

fn maiden(distance: u32, marks: u8, y: i32) -> ObservedRaceCard {
    ObservedRaceCard {
        aptitude_marks: Some(marks), expected_fans: Some(700), track_prefix: Some("函馆".into()),
        ..mk_card("初级零胜战", ObservedRaceGrade::Maiden, distance, "草地", false, false, y)
    }
}

#[test]
fn without_a_win_the_best_suited_maiden_race_comes_before_the_dated_one() {
    let mut r = dated();
    r.cfg.races.min_aptitude_grade = Some('A');
    let mut lobby = ObservedControls::default();
    lobby.race.first_win_missing = Some(true);
    r.ctrl.bind_live(&mut ScenarioContext::new(&r.game, &screen(SceneId::CultivationLobby), &r.cfg, 0), &lobby);
    let mut cards = vec![maiden(1200, 1, 760), graded("beta", 'S', 'S'), maiden(1800, 2, 900)];
    let mut list = mk_list(cards.clone(), false);
    r.swipe(list.clone(), false);
    r.swipe(list.clone(), true);
    let select = r.list(list.clone());
    assert_eq!(select, tap((360, 900), "select planned race"));
    r.send(&select);
    cards[2].is_selected = true;
    list.cards = cards;
    // The title is artwork, and the same on every maiden race of the day.
    list.selected_preview_name = Some("初级HAKODA零胜".into());
    let enter = r.list(list);
    assert_eq!(enter, tap((360, 1080), "enter planned race"));
    r.send(&enter);
    assert_eq!(r.ctrl.active_entered_race(&r.game), Some((900_037, Some(ObservedRaceGrade::Maiden))));
    let modal = RaceConfirmModal {
        kind: RaceConfirmKind::Registration, premium_currency: false, displayed_title: Some("初级零腔战".into()),
        course: Some((Some("函馆".into()), "草地".into(), 1800)), streak: None, proceed: Some((4, 5)), cancel: Some((8, 9)),
    };
    assert!(matches!(r.modal(modal.clone()), ActionIntent::Wait { .. }));
    assert_eq!(r.modal(modal), tap((4, 5), "confirm race registration"));

    // None can be entered today: train, and look again next turn.
    let mut r = dated();
    r.ctrl.first_win.record_known(&r.game.identity, true);
    let closed = ObservedRaceCard { is_unavailable: true, ..maiden(1800, 2, 900) };
    confirmed_skip(&mut r, mk_list(vec![graded("beta", 'S', 'S'), closed], false));
    assert_eq!(r.ctrl.first_win.outstanding(&r.game.identity), Some(true));
}

/// A run of 24 December stopped with a lost target because the artwork title of
/// one card read differently after the way back.
#[test]
fn a_maiden_race_is_found_again_whatever_its_title_reads() {
    let mut r = dated();
    r.ctrl.first_win.record_known(&r.game.identity, true);
    let page = |title: &str, selected| {
        let mut card = ObservedRaceCard { name_ocr: title.into(), is_selected: selected, ..maiden(1800, 2, 900) };
        card.track_prefix = Some("新潟".into());
        mk_list(vec![card], false)
    };
    r.swipe(page("初级零胜战", false), false);
    r.swipe(page("初级零腔战", false), true);
    let select = r.list(page("零胜战", false));
    assert_eq!(select, tap((360, 900), "select planned race"));
    r.send(&select);
    // The catalog has a race of this name, which is not today's.
    r.catalog.set_races_for_test(vec![uma_brain::CatalogRaceCourse {
        id: 9312, name: "经典级零胜".into(), grade: "GⅢ".into(), surface: "草地".into(), track: "新潟赛场".into(),
        distance: 1800, required_fans: 5000, turns: vec![36], ..Default::default()
    }]);
    let mut chosen = page("经典级零胜", true);
    chosen.selected_preview_name = Some("经典级零胜".into());
    let entry = ScannedRaceEntry::read(&chosen.cards[0], 37, Some(&r.catalog));
    assert_eq!(entry.catalog_id, None);
    for title in ["", "经典级零腔战"] {
        chosen.cards[0].name_ocr = title.into();
        assert_eq!(r.list(chosen.clone()), tap((360, 1080), "enter planned race"), "{title}");
    }
}

#[test]
fn a_whole_list_without_maiden_races_ends_a_wrong_missing_win() {
    let mut r = dated();
    r.ctrl.first_win.record_known(&r.game.identity, true);
    let list = mk_list(vec![graded("beta", 'S', 'S')], false);
    r.swipe(list.clone(), false);
    r.swipe(list.clone(), true);
    assert_eq!(r.list(list), tap((360, 800), "select planned race"));
    assert_eq!(r.ctrl.first_win.outstanding(&r.game.identity), Some(false));

    // An unread badge proves nothing.
    let mut r = dated();
    r.ctrl.first_win.record_known(&r.game.identity, true);
    let mut unread = graded("alpha", 'S', 'S');
    unread.grade = None;
    confirmed_skip(&mut r, mk_list(vec![graded("beta", 'S', 'S'), unread], false));
    assert_eq!(r.ctrl.first_win.outstanding(&r.game.identity), Some(true));
}

#[test]
fn missing_fans_add_the_race_with_the_most_fans_only_when_no_planned_one_is_left() {
    let offers = || {
        let mut alpha = graded("alpha", 'S', 'S');
        (alpha.expected_fans, alpha.tap_center.1) = (Some(4000), 760);
        let mut beta = graded("beta", 'G', 'S');
        (beta.expected_fans, beta.tap_center.1) = (Some(9000), 900);
        let mut list = mk_list(vec![alpha, beta], false);
        list.goal_fans_remaining = Some(1200);
        list
    };
    let visit = |plan: &[(u16, u32)], left: u16| {
        let mut r = dated();
        r.cfg.races.goal_check_lead_turns = 3;
        r.cfg.races.target_races_by_turn = plan.iter().copied().collect();
        let page = screen(SceneId::CultivationLobby);
        let mut ctx = ScenarioContext::new(&r.game, &page, &r.cfg, 0);
        ctx.goal_fan_urgency = Some((left, 1200));
        ctx.planned_race_turns = plan.iter().map(|&(day, _)| day).collect();
        let opens = ctx.race_owns_turn();
        r.ctrl.sync_turn(&ctx);
        (r, opens)
    };
    // The suited race wins over the larger purse.
    let (mut r, opens) = visit(&[(60, 10)], 3);
    assert!(opens);
    r.swipe(offers(), false);
    r.swipe(offers(), true);
    assert_eq!(r.list(offers()), tap((360, 760), "select planned race"));
    let only_unsuited = ObservedRaceList { cards: offers().cards[1..].to_vec(), ..offers() };
    let (mut r, _) = visit(&[(60, 10)], 3);
    r.swipe(only_unsuited.clone(), false);
    r.swipe(only_unsuited.clone(), true);
    assert_eq!(r.list(only_unsuited), tap((360, 900), "select planned race"));
    // The race planned for today is out of reach, so another one takes its place.
    let (mut r, opens) = visit(&[(36, 11)], 1);
    assert!(opens);
    r.swipe(offers(), false);
    r.swipe(offers(), true);
    assert_eq!(r.list(offers()), tap((360, 760), "select planned race"));
    // A planned race before the deadline, or a deadline outside the window, adds none.
    for (plan, left) in [(vec![(37, 12)], 3), (vec![(60, 10)], 4)] {
        let (mut r, opens) = visit(&plan, left);
        assert!(!opens, "{plan:?}");
        confirmed_skip(&mut r, offers());
    }
}

#[test]
fn a_lost_swipe_does_not_end_a_scan_the_scroll_bar_shows_unfinished() {
    let show_bar = |r: &mut Replay, thumb: std::ops::Range<usize>| {
        let (width, channels) = (r.frame.width as usize, r.frame.channels());
        let bytes = std::sync::Arc::make_mut(&mut r.frame.bytes);
        for y in 695..1014 {
            let c = if thumb.contains(&y) { [125, 120, 142] } else { [212, 210, 220] };
            for x in 697..704 {
                bytes[(y * width + x) * channels..][..3].copy_from_slice(&c);
            }
        }
    };
    let (top, bottom) = (696..865, 846..1014);
    let mut r = dated();
    // The planned race beta is not among the visible rows.
    let list = mk_list(vec![graded("alpha", 'S', 'S')], false);
    show_bar(&mut r, top.clone());
    r.swipe(list.clone(), false);
    r.swipe(list.clone(), false);
    assert_eq!(r.ctrl.list.coverage, ScanCoverage::Inconclusive);
    show_bar(&mut r, bottom);
    r.swipe(list.clone(), true);
    r.swipe(list.clone(), true);
    assert_eq!(r.ctrl.list.coverage, ScanCoverage::Inconclusive);
    show_bar(&mut r, top);
    assert_eq!(r.list(list), tap((80, 1210), "exit race list: no eligible race"));
}

#[test]
fn a_misread_title_does_not_block_the_only_race_of_a_finals_day() {
    // The catalog lists no finals, so only artwork readings can be compared.
    for (title, preview, enters) in [
        ("URA总决赛预赛", "URA总决寒预赛", true),
        ("URA总决寒预赛", "URA总决赛预赛", true),
        ("", "URA总决赛预赛", true),
        // Another race is selected.
        ("URA总决赛预赛", "beta", false),
    ] {
        let mut r = dated();
        r.game.turn = 74;
        let mut goal = card(title);
        (goal.is_goal, goal.is_selected) = (true, true);
        let mut list = mk_list(vec![goal], true);
        list.selected_preview_name = Some(preview.into());
        let intent = r.list(list);
        if enters {
            assert_eq!(intent, tap((360, 1080), "enter goal race"), "{title} {preview}");
            r.send(&intent);
            assert_eq!(r.ctrl.active_entered_race(&r.game), Some((900_074, Some(ObservedRaceGrade::G1))));
        } else {
            assert_eq!(intent, wait("await unique race selection"));
        }
    }
}

#[test]
fn a_preview_equal_to_the_goal_card_enters_even_with_an_unread_course() {
    let mut r = dated();
    r.game.turn = 66;
    // The printed course does not match, so the card has no catalog entry.
    r.catalog.set_races_for_test(vec![uma_brain::CatalogRaceCourse {
        id: 16, name: "天王奖（秋）".into(), grade: "G1".into(), surface: "turf".into(),
        distance: 2000, required_fans: 0, turns: vec![42], ..Default::default()
    }]);
    let mut goal = card("天王奖（秋）");
    (goal.is_goal, goal.is_selected) = (true, true);
    let mut list = mk_list(vec![goal], true);
    list.selected_preview_name = Some("天王奖（秋）".into());
    assert_eq!(r.list(list), tap((360, 1080), "enter goal race"));
}
