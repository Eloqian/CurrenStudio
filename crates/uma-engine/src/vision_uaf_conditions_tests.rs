use super::*;
use crate::ObservedControls;
use uma_core::{ScenarioKind, SourceEpoch};
use uma_vision::{UafLobbyObservation, VisionTurnObservation, aptitude_status::TraineeStatus};

const DETAIL: (i32, i32) = (645, 772);
const CLOSE: (i32, i32) = (360, 1180);

fn see(t: &mut VisionCareerTracker, scene: SceneId, turn: Option<u16>, page: Option<ConditionPage>) -> ObservedControls {
    let controls = ObservedControls {
        hud_turn: turn.map(|turn| VisionTurnObservation { turn: Some(turn), vital_pct: Some(80.0), ..Default::default() }),
        trainee_status: (scene == SceneId::SystemModal)
            .then(|| TraineeStatus { close_button: Some(CLOSE), ..Default::default() }),
        trainee_conditions: page,
        dismiss_notice: Some((50, 1230)),
        illness: Some(false),
        uaf: crate::UafObservation {
            lobby: Some(UafLobbyObservation { ability_button: Some(DETAIL), ..Default::default() }),
            ..Default::default()
        },
        ..Default::default()
    };
    t.observe_frame("fixture", SourceEpoch(1), "run", ScenarioKind::Uaf, scene, &controls);
    controls
}

fn page(ids: &[u8], at_top: bool, at_bottom: bool) -> Option<ConditionPage> {
    Some(ConditionPage { ids: ids.into(), at_top, at_bottom, drag: [(360, 1024), (360, 832)] })
}

fn at(action: Option<SweepAction>) -> Option<(i32, i32)> {
    match action {
        Some(SweepAction::Tap(ActionIntent::Tap { x, y, .. })) => Some((x, y)),
        _ => None,
    }
}

fn opened(turn: u16) -> VisionCareerTracker {
    let mut t = VisionCareerTracker::default();
    let lobby = see(&mut t, SceneId::CultivationLobby, Some(turn), None);
    assert_eq!(at(t.drive_conditions(SceneId::CultivationLobby, &lobby)), Some(DETAIL));
    t.note_conditions_opened(turn);
    t
}

#[test]
fn a_page_seen_twice_is_stored_closed_and_read_again_after_an_unknown_turn() {
    let mut t = opened(5);
    let c = see(&mut t, SceneId::SystemModal, None, page(&[CHARMING, PRACTICE_GREAT], true, true));
    assert!(matches!(t.drive_condition_page(&c, 0), SweepAction::Wait(_)));
    let c = see(&mut t, SceneId::SystemModal, None, page(&[CHARMING, PRACTICE_GREAT], true, true));
    let want = UafConditions { failure_bias: -5, charming: true, positive: false };
    assert_eq!(t.bundle.as_ref().unwrap().conditions, Some(want));
    assert_eq!(at(Some(t.drive_condition_page(&c, 100))), Some(CLOSE));
    let lobby = see(&mut t, SceneId::CultivationLobby, Some(5), None);
    assert!(t.drive_conditions(SceneId::CultivationLobby, &lobby).is_none());
    let lobby = see(&mut t, SceneId::CultivationLobby, Some(6), None);
    assert_eq!(at(t.drive_conditions(SceneId::CultivationLobby, &lobby)), Some(DETAIL));
}

#[test]
fn a_long_list_is_dragged_to_its_end_and_a_skipped_part_is_not_accepted() {
    for (second, complete) in [(vec![POSITIVE, 26, CLUMSY], true), (vec![26, CLUMSY], false)] {
        let mut t = opened(5);
        let mut last = None;
        for _ in 0..2 {
            let c = see(&mut t, SceneId::SystemModal, None, page(&[CHARMING, POSITIVE], true, false));
            last = Some(t.drive_condition_page(&c, 0));
        }
        assert!(matches!(last, Some(SweepAction::Tap(ActionIntent::Swipe { y1: 1024, y2: 832, .. }))));
        for _ in 0..2 {
            see(&mut t, SceneId::SystemModal, None, page(&second, false, true));
        }
        let want = UafConditions { failure_bias: 2, charming: true, positive: true };
        assert_eq!(t.bundle.as_ref().unwrap().conditions, complete.then_some(want));
    }
}

#[test]
fn an_unread_page_is_closed_and_opened_again_only_by_the_second_look() {
    let mut t = opened(5);
    let c = see(&mut t, SceneId::SystemModal, None, None);
    assert!(matches!(t.drive_condition_page(&c, 0), SweepAction::Wait(_)));
    assert_eq!(at(Some(t.drive_condition_page(&c, UNREAD_MS))), Some(CLOSE));
    let training = see(&mut t, SceneId::Training, Some(5), None);
    assert!(t.drive_conditions(SceneId::Training, &training).is_none());
    let details = crate::follow::FollowMissing::new("conditions", None, true);
    t.look_again(&t.reading_plan(&[details], Some(5), None), uma_core::SceneId::Training);
    let lobby = see(&mut t, SceneId::CultivationLobby, Some(5), None);
    assert_eq!(at(t.drive_conditions(SceneId::CultivationLobby, &lobby)), Some(DETAIL));
    t.note_conditions_opened(5);
    assert!(t.drive_conditions(SceneId::CultivationLobby, &lobby).is_none());
    assert_eq!(t.bundle.as_ref().unwrap().conditions, None);
    t.uaf.reading.missing = vec![crate::follow::FollowMissing::new("conditions", None, true)];
    let c = see(&mut t, SceneId::SystemModal, None, None);
    for ms in [0, UNREAD_MS * 2] {
        assert!(matches!(t.drive_condition_page(&c, ms), SweepAction::Wait(_)));
    }
    for _ in 0..2 {
        see(&mut t, SceneId::SystemModal, None, page(&[], true, true));
    }
    assert_eq!(at(Some(t.drive_condition_page(&c, UNREAD_MS * 2))), Some(CLOSE));
}

#[test]
fn details_only_join_ordered_overlaps_and_do_not_accumulate_still_frames() {
    let mut t = opened(5);
    let mut show = |ids: &[u8], top, bottom| {
        let mut last = None;
        for _ in 0..2 {
            last = Some(see(&mut t, SceneId::SystemModal, None, page(ids, top, bottom)));
        }
        let controls = last.unwrap();
        let action = t.drive_condition_page(&controls, 0);
        (action, t.bundle.as_ref().unwrap().conditions)
    };
    show(&[CHARMING, POSITIVE], true, false);
    // An ID in common is not enough if a confirmed row between them disappeared.
    let (movement, known) = show(&[CHARMING, CLUMSY], false, true);
    assert_eq!(known, None);
    assert!(matches!(movement, SweepAction::Tap(ActionIntent::Swipe { y1: 832, y2: 1024, .. })));
    show(&[CHARMING, POSITIVE], true, false);
    for _ in 0..8 { show(&[POSITIVE, 26], false, false); }
    let (action, known) = show(&[26, CLUMSY], false, true);
    assert_eq!(at(Some(action)), Some(CLOSE));
    assert_eq!(known, Some(UafConditions { failure_bias: 2, charming: true, positive: true }));
    assert_eq!(t.uaf.conditions.seen.as_slice(), &[CHARMING, POSITIVE, 26, CLUMSY]);
}

#[test]
fn details_conflicting_practice_effects_never_scroll_past_the_bottom() {
    let mut t = opened(5);
    for _ in 0..2 {
        see(&mut t, SceneId::SystemModal, None, page(&[CLUMSY, CHARMING], true, false));
    }
    let end = || page(&[CHARMING, PRACTICE_GOOD], false, true);
    see(&mut t, SceneId::SystemModal, None, end());
    let c = see(&mut t, SceneId::SystemModal, None, end());
    assert_eq!(t.bundle.as_ref().unwrap().conditions, None);
    assert!(matches!(t.drive_condition_page(&c, 0), SweepAction::Tap(ActionIntent::Swipe { y1: 832, y2: 1024, .. })));
    for _ in 0..2 {
        let c = see(&mut t, SceneId::SystemModal, None, page(&[CLUMSY, PRACTICE_GOOD], true, true));
        assert!(matches!(t.drive_condition_page(&c, 100), SweepAction::Wait(_)));
    }
    assert_eq!(t.bundle.as_ref().unwrap().conditions, None);
}

#[test]
fn details_a_swipe_without_movement_does_not_renew_the_initial_visit() {
    let mut t = opened(5);
    let top = || page(&[CHARMING, POSITIVE], true, false);
    see(&mut t, SceneId::SystemModal, None, top());
    for ms in [0, DRAG_RETRY_MS, DRAG_RETRY_MS * 2] {
        let c = see(&mut t, SceneId::SystemModal, None, top());
        assert!(matches!(t.drive_condition_page(&c, ms), SweepAction::Tap(ActionIntent::Swipe { .. })));
    }
    let c = see(&mut t, SceneId::SystemModal, None, top());
    assert_eq!(at(Some(t.drive_condition_page(&c, UNREAD_MS))), Some(CLOSE));
    assert_eq!(t.bundle.as_ref().unwrap().conditions, None);
}
