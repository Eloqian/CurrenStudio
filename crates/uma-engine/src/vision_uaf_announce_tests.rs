use super::*;
use crate::ObservedControls;
use uma_core::{Frame, PixelFormat, ScenarioKind, SourceEpoch, ViewportMapper};
use uma_vision::VisionTurnObservation;

const NONE: UafConditions = UafConditions { failure_bias: 0, charming: false, positive: false };

fn page(t: &mut VisionCareerTracker, scene: SceneId, turn: u16) {
    let controls = ObservedControls {
        hud_turn: Some(VisionTurnObservation { turn: Some(turn), vital_pct: Some(80.0), ..Default::default() }),
        ..Default::default()
    };
    t.observe_frame("fixture", SourceEpoch(1), "run", ScenarioKind::Uaf, scene, &controls);
}

/// A panel whose single line has a width of its own, so that each text differs.
fn panel(width: u32, ink: [u8; 3]) -> EventPanel {
    let mut bytes = vec![90u8; 720 * 1280 * 4];
    let mut fill = |x: std::ops::Range<u32>, y: std::ops::Range<u32>, rgb: [u8; 3]| {
        for i in y.flat_map(|y| x.clone().map(move |x| ((y * 720 + x) * 4) as usize)) {
            bytes[i..i + 3].copy_from_slice(&rgb);
        }
    };
    fill(18..702, 934..1134, [250; 3]);
    fill(18..702, 1134..1138, [225, 139, 255]);
    fill(74..74 + width, 984..1010, ink);
    let frame = Frame { width: 720, height: 1280, format: PixelFormat::Rgba8, frame_id: 1, captured_at_ms: 0, bytes: bytes.into() };
    uma_vision::event_panel::probe_event_panel(&frame, &ViewportMapper::from_size(720, 1280).unwrap()).unwrap()
}

/// Turn 5 with known conditions, ten seconds after its last page.
fn career(known: UafConditions) -> (VisionCareerTracker, u64) {
    let mut t = VisionCareerTracker::default();
    page(&mut t, SceneId::Training, 5);
    t.bundle.as_mut().unwrap().conditions = Some(known);
    let mut ms = 1_000;
    while ms < 11_000 {
        t.observe_event_text(ms, None, |_| unreachable!());
        ms += 50;
    }
    (t, ms)
}

/// Shows one text for a second. `line` is what can be read of it, empty for speech.
fn show(t: &mut VisionCareerTracker, ms: &mut u64, width: u32, line: Option<&str>) {
    let speech = line == Some("");
    let text = panel(width, if speech { [80, 40, 20] } else { [255, 120, 20] });
    for _ in 0..20 {
        t.observe_event_text(*ms, Some(text.clone()), |_| {
            assert!(!speech);
            line.map(|l| vec![l.to_owned()])
        });
        *ms += 50;
    }
    t.observe_event_text(*ms, None, |_| unreachable!());
    *ms += 50;
}

fn known(t: &VisionCareerTracker) -> Option<UafConditions> {
    t.bundle.as_ref().unwrap().conditions
}

#[test]
fn a_turn_whose_texts_were_read_keeps_or_updates_the_conditions() {
    let (mut t, mut ms) = career(NONE);
    show(&mut t, &mut ms, 200, Some("体力回复了20"));
    page(&mut t, SceneId::CultivationLobby, 6);
    assert_eq!(known(&t), Some(NONE));
    show(&mut t, &mut ms, 210, Some("获得了状态“拙于练习”"));
    show(&mut t, &mut ms, 220, Some("获得了状态“惹人喜爱”"));
    page(&mut t, SceneId::CultivationLobby, 7);
    assert_eq!(known(&t), Some(UafConditions { failure_bias: 2, charming: true, positive: false }));
}

#[test]
fn a_text_that_was_missed_or_not_read_makes_the_page_due() {
    let next_page = |t: &mut VisionCareerTracker, turn| {
        page(t, SceneId::CultivationLobby, turn);
        known(t)
    };
    // Nothing but speech between two turns.
    let (mut t, mut ms) = career(NONE);
    show(&mut t, &mut ms, 200, Some(""));
    assert_eq!(next_page(&mut t, 6), None);
    // A text on show for a second that stays unreadable, among others that were read.
    let (mut t, mut ms) = career(NONE);
    show(&mut t, &mut ms, 200, None);
    show(&mut t, &mut ms, 210, Some("体力回复了20"));
    assert_eq!(next_page(&mut t, 6), None);
    // No picture for as long as an announcement lasts.
    let (mut t, mut ms) = career(NONE);
    ms += BLIND_MS;
    show(&mut t, &mut ms, 200, Some("体力回复了20"));
    assert_eq!(next_page(&mut t, 6), None);
    // An earlier date belongs to another career.
    let (mut t, mut ms) = career(NONE);
    show(&mut t, &mut ms, 200, Some("体力回复了20"));
    assert_eq!(next_page(&mut t, 1), None);
}

#[test]
fn a_line_that_stays_while_others_join_it_is_missed_after_the_same_time() {
    for (step, kept) in [(150, true), (350, false)] {
        let (mut t, mut ms) = career(NONE);
        show(&mut t, &mut ms, 200, Some("体力减少了10"));
        // No two pictures are alike, so none of these texts can be read.
        for width in [210, 220, 230, 240] {
            t.observe_event_text(ms, Some(panel(width, [255, 120, 20])), |_| unreachable!());
            ms += step;
        }
        show(&mut t, &mut ms, 250, Some("体力回复了20"));
        page(&mut t, SceneId::CultivationLobby, 6);
        assert_eq!(known(&t), kept.then_some(NONE), "{step}");
    }
}

#[test]
fn a_pause_hides_something_only_after_an_event_began() {
    // Two pages of one turn. A long decision or a slow page is not an event.
    let (mut t, mut ms) = career(NONE);
    page(&mut t, SceneId::Training, 5);
    ms += 6_000;
    t.observe_event_text(ms, None, |_| unreachable!());
    page(&mut t, SceneId::Training, 5);
    show(&mut t, &mut ms, 200, Some("体力减少了10"));
    page(&mut t, SceneId::CultivationLobby, 6);
    assert_eq!(known(&t), Some(NONE));
    // The first two seconds after a page are too short for an announcement.
    for (pause, kept) in [(1_200, true), (6_000, false)] {
        let (mut t, mut ms) = career(NONE);
        page(&mut t, SceneId::Training, 5);
        ms += pause;
        show(&mut t, &mut ms, 200, Some("体力减少了10"));
        page(&mut t, SceneId::CultivationLobby, 6);
        assert_eq!(known(&t), kept.then_some(NONE));
    }
}

#[test]
fn the_text_before_the_first_page_of_a_turn_does_not_vouch_for_its_action() {
    let (mut t, mut ms) = career(NONE);
    show(&mut t, &mut ms, 200, Some("体力减少了10"));
    // The date changes with this choice, before the lobby is shown.
    page(&mut t, SceneId::EventChoice, 6);
    show(&mut t, &mut ms, 210, Some("体力回复了15"));
    page(&mut t, SceneId::CultivationLobby, 6);
    assert_eq!(known(&t), Some(NONE));
    show(&mut t, &mut ms, 220, Some(""));
    page(&mut t, SceneId::CultivationLobby, 7);
    assert_eq!(known(&t), None);
}

#[test]
fn the_answer_to_a_choice_must_be_read_before_the_next_page() {
    for answered in [true, false] {
        let (mut t, mut ms) = career(NONE);
        show(&mut t, &mut ms, 200, Some("体力减少了10"));
        page(&mut t, SceneId::EventChoice, 5);
        show(&mut t, &mut ms, 205, Some(""));
        if answered {
            show(&mut t, &mut ms, 210, Some("体力回复了20"));
        }
        page(&mut t, SceneId::CultivationLobby, 6);
        assert_eq!(known(&t), answered.then_some(NONE));
    }
}

#[test]
fn only_a_line_that_settles_the_value_is_taken_from_the_text() {
    let clumsy = UafConditions { failure_bias: 2, ..NONE };
    let good = UafConditions { failure_bias: -2, ..NONE };
    let positive = UafConditions { positive: true, ..NONE };
    for (before, line, after) in [
        (NONE, "获得了状态“皮肤粗糙”", Some(NONE)),
        (NONE, "获得了状态“积极乐观”", Some(positive)),
        (clumsy, "“拙于练习”已改善", Some(NONE)),
        (clumsy, "当前已成为“拙于练习”", Some(clumsy)),
        // The ring that tells the two levels apart is not in the text.
        (NONE, "获得了状态“善于练习”", None),
        (good, "获得了状态“拙于练习”", None),
        (positive, "干劲有所下降", None),
        (NONE, "干劲有所下降", Some(NONE)),
        (positive, "体力回复了20", Some(positive)),
    ] {
        assert_eq!(before.after(line, false), after, "{line}");
    }
}

#[test]
fn following_a_clear_mood_rise_keeps_positive_thinking_across_the_turn() {
    let positive = UafConditions { positive: true, charming: true, failure_bias: -2 };
    let (mut t, mut ms) = career(positive);
    t.uaf.event_text.by_hand = true;
    for (turn, line) in [(6, "干劲有所提高"), (7, "干劲上升了"), (8, "干劲有所提高！"), (9, "干劲上升了。")] {
        show(&mut t, &mut ms, 200, Some(line));
        page(&mut t, SceneId::CultivationLobby, turn);
        assert_eq!(known(&t), Some(positive), "{line}");
    }
    show(&mut t, &mut ms, 210, Some("“积极乐观”已改善"));
    assert_eq!(known(&t), Some(UafConditions { positive: false, ..positive }));
}

#[test]
fn a_mood_rise_does_not_excuse_ambiguous_or_negative_news() {
    let positive = UafConditions { positive: true, ..NONE };
    for line in [
        "干劲有所下降", "干劲降低了", "干劲没有上升", "干劲未上升了", "干劲上升了？",
        "干劲上升了但随后下降", "干劲上升了，积极乐观消失了", "干劲", "干劲上",
        "干劲有所提", "干劲有所提高？", "干劲有所提高，但又下降", "干劲持续保持“极佳”",
    ] {
        let (mut t, mut ms) = career(positive);
        t.uaf.event_text.by_hand = true;
        show(&mut t, &mut ms, 200, Some(line));
        assert_eq!(known(&t), None, "{line}");
    }
    let (mut t, mut ms) = career(positive);
    show(&mut t, &mut ms, 200, Some("干劲有所提高"));
    assert_eq!(known(&t), None, "automatic play still verifies the condition");
}

/// 27 December: the player tapped through the texts at twenty seconds a turn and was sent to
/// 能力详情 again and again.
#[test]
fn a_player_who_taps_through_the_texts_keeps_the_conditions_on_record() {
    let good = UafConditions { failure_bias: -2, ..NONE };
    let lobby = |t: &mut VisionCareerTracker, turn, illness| {
        let controls = ObservedControls {
            hud_turn: Some(VisionTurnObservation { turn: Some(turn), vital_pct: Some(80.0), ..Default::default() }),
            illness, ..Default::default()
        };
        t.observe_frame("fixture", SourceEpoch(1), "run", ScenarioKind::Uaf, SceneId::CultivationLobby, &controls);
    };
    let (mut t, mut ms) = career(good);
    t.uaf.event_text.by_hand = true;
    for turn in 6..9 {
        show(&mut t, &mut ms, 200, None);
        lobby(&mut t, turn, Some(false));
        assert_eq!(known(&t), Some(good), "{turn}");
    }
    // A text that was read still counts.
    show(&mut t, &mut ms, 210, Some("获得了状态“惹人喜爱”"));
    lobby(&mut t, 9, None);
    assert_eq!(known(&t), Some(UafConditions { charming: true, ..good }));
    // The infirmary lights up: something has changed for certain.
    show(&mut t, &mut ms, 220, None);
    lobby(&mut t, 10, Some(true));
    assert_eq!(known(&t), None);
    // The automatic career that follows looks for itself.
    let (mut t, mut ms) = career(good);
    t.uaf.event_text.by_hand = true;
    show(&mut t, &mut ms, 200, None);
    lobby(&mut t, 6, Some(false));
    t.end_by_hand();
    assert_eq!(known(&t), None);
}
