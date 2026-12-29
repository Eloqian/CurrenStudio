use super::*;
use crate::{
    BatchPolicy, ScenarioRouter, StateCommitter, Watchdog,
    flow::TurnOption,
    runtime_tests::{proposal, screen},
    vision_career::VisionCareerTracker,
    vision_career_uaf::note_uaf_dispatched,
    vision_uaf_state::PendingUafActionKind,
};
use uma_core::{AppConfig, ScenarioKind, SourceEpoch, StateSource};
use uma_vision::{ObservedOutingModal, VisionTurnObservation};

const FRIEND: Point = (3, 4);
const TRAINEE: Point = (5, 6);

fn lobby(tracker: &mut VisionCareerTracker, turn: u16) {
    tracker.observe_frame(
        "fixture",
        SourceEpoch(1),
        "outing",
        ScenarioKind::Uaf,
        SceneId::CultivationLobby,
        &ObservedControls {
            hud_turn: Some(VisionTurnObservation {
                turn: Some(turn),
                ..Default::default()
            }),
            ..Default::default()
        },
    );
}

fn open(train: i32) -> VisionCareerTracker {
    let mut tracker = VisionCareerTracker::default();
    lobby(&mut tracker, 10);
    let history = &mut tracker.uaf.history;
    history.init_turn1();
    history.friend_stage = Some(2);
    let mut levels = [Some(10); 15];
    levels[0] = Some(9);
    history.apply_sport_levels(10, levels, true);
    note_uaf_dispatched(
        &mut tracker,
        10,
        &tap((1, 2), "select turn option"),
        &[TurnOption {
            train,
            target: (1, 2),
            visual_score: None,
            consumes: None,
        }],
    );
    assert!(matches!(
        tracker.uaf.history.pending_action.as_ref().unwrap().kind,
        PendingUafActionKind::Outing { is_friend: None }
    ));
    tracker
}

fn pick(target: Point, rows: ObservedOutingModal) -> ActionIntent {
    pick_with(UafGuests::None, target, rows)
}

fn pick_with(guests: UafGuests, target: Point, rows: ObservedOutingModal) -> ActionIntent {
    let mut p = proposal("outing");
    p.scenario = ScenarioKind::Uaf;
    p.max_turn = 78;
    p.turn = 10;
    p.scene = SceneId::Outing;
    let game = StateCommitter::new("fixture", StateSource::Vision)
        .commit(p)
        .unwrap();
    let cfg = AppConfig::default();
    let screen = screen(SceneId::Outing);
    let mut ctx = ScenarioContext::new(&game, &screen, &cfg, 0);
    ctx.flow_input.continue_button = Some(target);
    ctx.outing = rows;
    ctx.uaf_guests = guests;
    ScenarioRouter::new(BatchPolicy::default(), Watchdog::new(100, 200, 300, 0))
        .decide(&ctx)
        .intent
}

fn picker() -> ObservedOutingModal {
    ObservedOutingModal {
        group_entry_tap: Some(FRIEND),
        trainee_tap: Some(TRAINEE),
        buttons: vec![(0, FRIEND), (1, TRAINEE)],
        ..Default::default()
    }
}

#[test]
fn outing_heat_follows_the_completed_participant() {
    for (train, target, used) in [(8, FRIEND, 4), (7, TRAINEE, 5)] {
        let mut tracker = open(train);
        tracker.uaf.history.friend_outings_used = Some(used);
        let mut rows = picker();
        if used == 5 {
            rows.group_entry_tap = None;
            rows.buttons = vec![(0, TRAINEE)];
        }
        let intent = pick(target, rows);
        assert!(matches!(intent, ActionIntent::Tap { x, y, .. } if (x, y) == target));
        note_uaf_dispatched(&mut tracker, 10, &intent, &[]);
        assert_eq!(tracker.uaf.history.friend_outings_used, Some(used));
        assert_eq!(tracker.uaf.history.color_totals[0], Some(49));
        assert_eq!(tracker.uaf.history.buff_num[0], Some(0));
        lobby(&mut tracker, 11);
        lobby(&mut tracker, 11);
        let h = &tracker.uaf.history;
        assert_eq!(h.friend_outings_used, Some(5));
        let gain = u8::from(target == FRIEND);
        assert_eq!(h.sport_levels[0], Some(9 + gain));
        assert!(h.sport_levels[1..].iter().all(|&lv| lv == Some(10 + gain)));
        assert_eq!(h.color_totals[0], Some(49 + 5 * u16::from(gain)));
        assert_eq!(h.buff_num[0], Some(2 * gain));
        assert_eq!(h.heat_active[0], Some(target == FRIEND));
    }
}

#[test]
fn cancelled_or_ambiguous_outing_requires_fresh_history() {
    let mut duplicate = picker();
    duplicate.buttons.push((2, (3, 7)));
    for rows in [ObservedOutingModal::default(), duplicate] {
        assert!(matches!(pick(FRIEND, rows), ActionIntent::Wait { .. }));
    }
    for cancelled in [true, false] {
        let mut tracker = open(7);
        if cancelled {
            note_uaf_dispatched(&mut tracker, 10, &pick(FRIEND, picker()), &[]);
            lobby(&mut tracker, 10);
            assert!(tracker.uaf.history.pending_action.is_none());
        }
        lobby(&mut tracker, 11);
        let h = &tracker.uaf.history;
        assert!(h.needs_overview_peek(11));
        assert_eq!(h.heat_active, [None; 3]);
        assert_eq!(h.friend_outings_used, None);
        assert_eq!(h.non_race_turns, 0);
        assert_eq!(h.last_turn_not_train, None);
    }
}

#[test]
fn spent_friend_cannot_earn_a_sixth_bonus() {
    let mut tracker = open(8);
    tracker.uaf.history.friend_outings_used = Some(5);
    note_uaf_dispatched(&mut tracker, 10, &pick(FRIEND, picker()), &[]);
    lobby(&mut tracker, 11);
    let h = &tracker.uaf.history;
    assert_eq!(h.friend_outings_used, Some(5));
    assert_eq!(h.sport_levels, [None; 15]);
    assert_eq!(h.color_totals, [None; 3]);
    assert!(h.needs_overview_peek(11));
}

/// Recorded on 25 December, turn 2: the lobby was read once more after the touch, and the turn was lost.
#[test]
fn going_out_alone_survives_the_lobby_that_is_still_in_sight() {
    let mut tracker = VisionCareerTracker::default();
    lobby(&mut tracker, 2);
    tracker.uaf.history.init_turn1();
    let option = TurnOption { train: 7, target: (1, 2), visual_score: None, consumes: None };
    note_uaf_dispatched(&mut tracker, 2, &tap((1, 2), "select turn option"), &[option]);
    lobby(&mut tracker, 2);
    lobby(&mut tracker, 3);
    let h = &tracker.uaf.history;
    assert_eq!((h.friend_stage, h.friend_outings_used), (Some(0), Some(0)));
    assert_eq!(h.last_turn_not_train, Some(true));
    assert_eq!(h.non_race_turns, 1 << 1);
}

#[test]
fn with_other_friends_in_the_deck_she_goes_first_and_a_group_is_left_at_home() {
    const OTHER: Point = (3, 9);
    let list = |friends: &[Point], her: Option<Point>| {
        let rows = friends.iter().copied().chain([TRAINEE]).enumerate().collect();
        ObservedOutingModal { buttons: rows, group_entry_tap: friends.first().copied(), trainee_tap: Some(TRAINEE),
            friend_listed: her.is_some().then_some(true), friend_tap: her, ..Default::default() }
    };
    use UafGuests::{Friends, WithGroup};
    for (guests, rows, target, why) in [
        (Friends, list(&[OTHER, FRIEND], Some(FRIEND)), FRIEND, PICK_FRIEND),
        (WithGroup, list(&[OTHER, FRIEND], Some(FRIEND)), FRIEND, PICK_FRIEND),
        (Friends, list(&[OTHER], None), OTHER, PICK_GUEST),
        (Friends, list(&[OTHER, FRIEND], None), TRAINEE, PICK_TRAINEE),
        (WithGroup, list(&[OTHER], None), TRAINEE, PICK_TRAINEE),
    ] {
        let first = rows.buttons[0].1;
        match pick_with(guests, first, rows) {
            ActionIntent::Tap { x, y, reason } => assert_eq!(((x, y), reason.as_str()), (target, why)),
            other => panic!("{other:?}"),
        }
    }
    // An outing with somebody else ends the turn like any other and raises no sport.
    let mut tracker = open(8);
    tracker.deck_slots = deck(30021);
    note_uaf_dispatched(&mut tracker, 10, &pick_with(Friends, OTHER, list(&[OTHER], None)), &[]);
    lobby(&mut tracker, 11);
    let h = &tracker.uaf.history;
    assert_eq!((h.last_turn_not_train, h.sport_levels[1]), (Some(true), Some(10)));
}

fn deck(first: u32) -> [Option<uma_vision::ObservedDeckSlot>; 6] {
    std::array::from_fn(|slot| Some(uma_vision::ObservedDeckSlot {
        slot, card_id: Some(if slot == 0 { first } else { 30110 }), limit_break: Some(4), live_vector: None,
    }))
}

/// Her name was not read, so the friend who came along may have been her.
#[test]
fn the_totals_after_an_outing_with_somebody_unread_tell_who_it_was() {
    let went = |stage, before: Option<Option<u16>>, totals: [Option<u16>; 3]| {
        let mut tracker = open(8);
        tracker.deck_slots = deck(30188);
        tracker.uaf.history.friend_stage = Some(stage);
        note_uaf_dispatched(&mut tracker, 10, &tap(FRIEND, PICK_GUEST), &[]);
        let page = |totals| ObservedControls {
            hud_turn: Some(VisionTurnObservation { turn: Some(11), ..Default::default() }),
            uaf: UafObservation {
                lobby: Some(uma_vision::UafLobbyObservation { color_totals: totals, ..Default::default() }), ..Default::default()
            },
            ..Default::default()
        };
        for totals in before.map(|first| [first; 3]).into_iter().chain([totals]) {
            tracker.observe_frame("fixture", SourceEpoch(1), "outing", ScenarioKind::Uaf, SceneId::CultivationLobby, &page(totals));
        }
        let h = &tracker.uaf.history;
        (h.sport_levels[1], h.friend_stage, h.friend_outings_used, h.last_turn_not_train, h.needs_overview_peek(11))
    };
    let (alone, hers) = ([49, 50, 50].map(Some), [54, 55, 55].map(Some));
    // The totals can be read later than the turn.
    for before in [None, Some(None)] {
        assert_eq!(went(1, before, alone), (Some(10), Some(1), Some(0), Some(true), false));
        assert_eq!(went(1, before, hers), (Some(11), Some(2), Some(1), Some(true), false));
        // One total that fits is not enough while the others are unread.
        let mut tracker = open(8);
        tracker.deck_slots = deck(30188);
        tracker.uaf.history.friend_stage = Some(1);
        note_uaf_dispatched(&mut tracker, 10, &tap(FRIEND, PICK_GUEST), &[]);
        tracker.on_uaf_handoff(false);
        for totals in [[Some(54), None, None], [54, 50, 50].map(Some)] {
            let mut page = ObservedControls { hud_turn: Some(VisionTurnObservation { turn: Some(11), ..Default::default() }), ..Default::default() };
            page.uaf.lobby = Some(uma_vision::UafLobbyObservation { color_totals: totals, ..Default::default() });
            tracker.observe_frame("fixture", SourceEpoch(1), "outing", ScenarioKind::Uaf, SceneId::CultivationLobby, &page);
        }
        assert_eq!((tracker.uaf.history.friend_stage, tracker.uaf.history.friend_outings_used), (None, None));
        // Neither: something else happened, and nothing is made up.
        let (_, stage, used, rested, reread) = went(1, before, [49, 58, 50].map(Some));
        assert_eq!((stage, used, rested, reread), (None, None, None, true));
    }
    // Nobody who was never met comes along.
    assert_eq!(went(0, None, alone), (Some(10), Some(0), Some(0), Some(true), false));
}

/// The lobby showed no total, so the overview is the first page that can tell.
#[test]
fn the_overview_tells_as_well_who_came_along() {
    let went = |totals: [u16; 3]| {
        let mut tracker = open(8);
        tracker.deck_slots = deck(30188);
        tracker.uaf.history.friend_stage = Some(1);
        note_uaf_dispatched(&mut tracker, 10, &tap(FRIEND, PICK_GUEST), &[]);
        let page = |uaf| ObservedControls {
            hud_turn: Some(VisionTurnObservation { turn: Some(11), ..Default::default() }), uaf, ..Default::default()
        };
        let lobby = UafObservation { lobby: Some(Default::default()), ..Default::default() };
        let overview = UafObservation {
            overview: Some(uma_vision::UafSportOverviewObservation { visible: true, color_totals: totals.map(Some), ..Default::default() }),
            ..Default::default()
        };
        for (scene, uaf) in [(SceneId::CultivationLobby, lobby), (SceneId::UafSportOverview, overview)] {
            tracker.observe_frame("fixture", SourceEpoch(1), "outing", ScenarioKind::Uaf, scene, &page(uaf));
        }
        let h = &tracker.uaf.history;
        (h.friend_stage, h.friend_outings_used, h.last_turn_not_train)
    };
    assert_eq!(went([54, 55, 55]), (Some(2), Some(1), Some(true)));
    assert_eq!(went([49, 50, 50]), (Some(1), Some(0), Some(true)));
}

/// The name of the one who came along was not read, and the turn after it was not seen either.
#[test]
fn an_unread_companion_before_a_gap_is_counted_from_her_own_turn() {
    for (from, to) in [(36, 38), (60, 62), (20, 22)] {
        for (level, used) in [(33, 4), (32, 3)] {
            let mut tracker = VisionCareerTracker::default();
            lobby(&mut tracker, from);
            tracker.deck_slots = deck(30188);
            let history = &mut tracker.uaf.history;
            history.apply_sport_levels(from, [Some(32); 15], true);
            history.confirm_levels(from, [Some(160); 3]);
            (history.friend_stage, history.friend_outings_used) = (Some(2), Some(3));
            note_uaf_dispatched(&mut tracker, from, &tap(FRIEND, PICK_GUEST), &[]);
            tracker.on_uaf_handoff(false);
            let total = Some(5 * u16::from(level));
            let page = |uaf| ObservedControls {
                hud_turn: Some(VisionTurnObservation { turn: Some(to), ..Default::default() }), uaf, ..Default::default()
            };
            let lobby = UafObservation {
                lobby: Some(uma_vision::UafLobbyObservation { color_totals: [total; 3], ..Default::default() }), ..Default::default()
            };
            let overview = UafObservation {
                overview: Some(uma_vision::UafSportOverviewObservation {
                    visible: true, color_totals: [total; 3], sport_levels: [Some(level); 15], ..Default::default()
                }),
                ..Default::default()
            };
            for (scene, uaf) in [(SceneId::CultivationLobby, lobby), (SceneId::UafSportOverview, overview)] {
                tracker.observe_frame("fixture", SourceEpoch(1), "outing", ScenarioKind::Uaf, scene, &page(uaf));
            }
            assert_eq!(tracker.uaf.history.friend_outings_used, Some(used), "{from} {to} {level}");
        }
    }
}
