//! The answers of an event are drawn before its title.
use super::*;

const FIRST: Point = (360, 719);
const SECOND: Point = (360, 831);

fn event(title: Option<&str>, answers: usize) -> ObservedControls {
    ObservedControls {
        event_title_ocr: title.map(Into::into),
        event_row_count: Some(answers),
        choice_buttons: [(0, FIRST), (1, SECOND)][..answers].to_vec(),
        ..Default::default()
    }
}

/// The player wants the second answer of 粗人.
fn game() -> Game {
    game_with(Default::default())
}

fn game_with(mode: uma_core::EventRewardMode) -> Game {
    let mut cfg = AppConfig::default();
    cfg.parity.event_reward_mode = mode;
    cfg.events.overrides.insert(501016514, 1);
    let mut game = Game::new(30, cfg);
    game.svc.load_game_data(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/game_data")).unwrap();
    game.see(0, SceneId::CultivationLobby, &Default::default());
    game
}

#[test]
fn ryoka_choice_trace_uses_the_actual_row_and_does_not_copy_ocr() {
    let title = "也在你的心中点亮明灯";
    for (index, point) in [(0, FIRST), (1, SECOND)] {
        let mut game = game_with(uma_core::EventRewardMode::AlwaysSecond);
        let mut cfg = game.svc.config_snapshot();
        cfg.events.overrides.insert(809044007, index);
        game.svc.update_config(cfg).unwrap();
        assert!(game.see(1_000, SceneId::EventChoice, &event(None, 2)).is_empty());
        let mut page = event(Some(title), 2);
        page.choice_labels.push((0, "private OCR".into()));
        assert_eq!(game.see(1_200, SceneId::EventChoice, &page), [point]);
        let bundle = game.svc.export_diagnostics();
        let inputs = bundle["career"]["recent_inputs"].as_array().unwrap();
        let choices: Vec<_> = inputs.iter().filter(|v| v["event_choice"].is_object()).collect();
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0]["event_choice"], serde_json::json!({
            "event_id": 809044007, "configured_index": index, "selected_index": index,
            "source": "override", "title_read": true
        }));
        assert_eq!(choices[0]["y"], point.1);
        assert_eq!(choices[0]["result"], "sent");
        assert!(!bundle.to_string().contains(title) && !bundle.to_string().contains("private OCR"));
        assert!(game.receipts().is_empty());
    }
}

#[test]
fn unknown_and_fixed_answers_disclose_the_rule_without_guessing_an_id() {
    use uma_core::EventRewardMode::*;
    for (mode, expected, index, source) in [(Smart, FIRST, 0, "fallback_first"), (AlwaysSecond, SECOND, 1, "fixed_second")] {
        let mut game = game_with(mode);
        for i in 0..4 {
            assert!(game.see(1_000 + i * 200, SceneId::EventChoice, &event(None, 2)).is_empty());
        }
        assert_eq!(game.see(1_800, SceneId::EventChoice, &event(None, 2)), [expected]);
        let bundle = game.svc.export_diagnostics();
        let last = bundle["career"]["recent_inputs"].as_array().unwrap().last().unwrap();
        assert_eq!(bundle["career"]["recent_event_choices"][0], *last);
        assert_eq!(last["event_choice"], serde_json::json!({
            "event_id": null, "configured_index": null, "selected_index": index,
            "source": source, "title_read": false
        }));
    }
}

/// 24 December, 14:55:54: two pictures showed both answers without the title, and the
/// first answer was taken at once.
#[test]
fn an_event_waits_for_its_title_before_it_is_answered() {
    use uma_core::EventRewardMode::*;
    // Always taking the first answer still leaves this event to the player's own choice.
    for mode in [Smart, AlwaysFirst] {
        let mut game = game_with(mode);
        for ms in [1_000, 1_200] {
            assert_eq!(game.see(ms, SceneId::EventChoice, &event(None, 2)), [], "{mode:?}: {}", game.intent());
        }
        assert_eq!(game.see(1_400, SceneId::EventChoice, &event(Some("粗人"), 2)), [SECOND], "{mode:?}: {}", game.intent());
    }
}

#[test]
fn a_title_that_never_appears_holds_an_event_only_for_a_few_pictures() {
    let mut game = game();
    for start in [1_000, 10_000] {
        for n in 0..4 {
            assert_eq!(game.see(start + n * 200, SceneId::EventChoice, &event(None, 2)), [], "{}", game.intent());
            // A moving picture in between does not start the count again.
            game.show(start + n * 200 + 100, SceneId::Unknown, None, false, &Default::default());
        }
        assert_eq!(game.see(start + 800, SceneId::EventChoice, &event(None, 2)), [FIRST], "{}", game.intent());
        // The next event gets its own time.
        game.see(start + 5_000, SceneId::CultivationLobby, &Default::default());
    }
}

#[test]
fn a_single_answer_or_an_unknown_title_needs_no_wait() {
    for page in [event(None, 1), event(Some("没有这个事件"), 2)] {
        let mut game = game();
        assert_eq!(game.see(1_000, SceneId::EventChoice, &page), [FIRST], "{}", game.intent());
    }
}

fn ryoka(title: Option<&str>) -> ObservedControls {
    let mut page = event(title, 2);
    page.event_owner = Some(uma_brain::EventOwner::Support);
    page.choice_texts = vec!["有个超级可爱的魅力人物··".into(), "有一个品味爆棚的人…".into()];
    // The ellipsis on the second line was enough to lose its high-confidence label.
    page.choice_labels = vec![(0, page.choice_texts[0].clone())];
    page
}

#[test]
fn configured_answers_survive_an_unreadable_event_title() {
    use uma_core::EventRewardMode::{AlwaysFirst, AlwaysSecond};
    for (index, mode, expected) in [(0, AlwaysSecond, FIRST), (1, AlwaysFirst, SECOND)] {
        for title in [None, Some("也在你的心")] {
            let mut game = game_with(mode);
            let mut cfg = game.svc.config_snapshot();
            cfg.events.overrides.insert(809044007, index);
            cfg.events.pause_on_unknown = true;
            game.svc.update_config(cfg).unwrap();
            let page = ryoka(title);
            if title.is_none() {
                for i in 0..4 {
                    assert!(game.see(1_000 + i * 200, SceneId::EventChoice, &page).is_empty());
                }
            }
            assert_eq!(game.see(1_800, SceneId::EventChoice, &page), [expected]);
            let diag = game.svc.export_diagnostics();
            let last = diag["career"]["recent_inputs"].as_array().unwrap().last().unwrap();
            assert_eq!(last["event_choice"], serde_json::json!({
                "event_id": 809044007, "configured_index": index, "selected_index": index,
                "source": "override", "title_read": title.is_some()
            }));
            assert!(!diag.to_string().contains("超级可爱"));
            assert!(game.receipts().is_empty());
        }
    }
}

#[test]
fn one_label_or_a_different_owner_cannot_identify_an_event() {
    for which in 0..4 {
        let mut game = game_with(uma_core::EventRewardMode::AlwaysSecond);
        let mut cfg = game.svc.config_snapshot();
        cfg.events.overrides.insert(809044007, 0);
        game.svc.update_config(cfg).unwrap();
        let mut page = ryoka(Some("标题不清"));
        match which {
            0 => { page.choice_texts.pop(); }
            1 => page.choice_texts[1] = "有一个品味".into(),
            2 => page.event_owner = Some(uma_brain::EventOwner::Trainee),
            _ => page.choice_texts.reverse(),
        }
        assert_eq!(game.see(1_000, SceneId::EventChoice, &page), [SECOND]);
    }
}

#[test]
fn a_late_title_outranks_temporary_event_text_and_inputs_do_not_evict_its_record() {
    let mut game = game();
    let mut cfg = game.svc.config_snapshot();
    cfg.events.overrides.insert(809044007, 0);
    game.svc.update_config(cfg).unwrap();
    assert!(game.see(1_000, SceneId::EventChoice, &ryoka(None)).is_empty());
    assert_eq!(game.see(1_200, SceneId::EventChoice, &event(Some("粗人"), 2)), [SECOND]);
    let title = game.svc.export_diagnostics()["career"]["recent_event_choices"][0].clone();
    assert_eq!(title["event_choice"]["event_id"], 501016514);
    let frame = Frame { frame_id: 9, width: 90, height: 160, format: uma_core::PixelFormat::Rgba8,
        captured_at_ms: 8_000, bytes: vec![0; 90 * 160 * 4].into() };
    let tap = ActionIntent::Tap { x: 10, y: 20, reason: "ordinary navigation".into() };
    for n in 0..70 {
        game.svc.runtime.lock().unwrap().vision_tracker.trace_input(9_000 + n, None, SceneId::Training, &frame, &tap, "sent");
    }
    let bundle = game.svc.export_diagnostics();
    let recent = bundle["career"]["recent_inputs"].as_array().unwrap();
    assert!(recent.iter().all(|v| v.get("event_choice").is_none()));
    assert_eq!(bundle["career"]["recent_event_choices"], serde_json::json!([title]));
}
