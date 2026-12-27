use super::*;
use super::super::burst::tests::{Ledger, Taps, mapper, picture, session};

const TARGET: Point = (359, 1068);

fn chosen_two(advised: u8, consultation: UafConsultationKind) -> (EngineService, Arc<Taps>, Ledger) {
    let (svc, dev, ledger) = session(5);
    let game = svc.snapshot().game.unwrap();
    let action = UafAction::Train { slot: advised, consultation };
    svc.runtime.lock().unwrap().vision_tracker.uaf.reading.decided =
        Some(crate::vision_uaf_reading::Decided::fixture(game.identity.clone(), action));
    let sent = picture(Some(0), true).frame_id;
    let screen = ScreenSnapshot { frame_id: sent, scene: SceneId::Training, confidence: 1., stable: true };
    let intent = ActionIntent::Tap { x: TARGET.0, y: TARGET.1, reason: "select turn option".into() };
    let options = [TurnOption { train: 2, target: TARGET, visual_score: None, consumes: None }];
    let decision = observed_decision(&game, &screen, &intent, "fixture");
    {
        let mut rt = svc.runtime.lock().unwrap();
        rt.chosen = Chosen::after(&decision, &screen, &options, &rt.vision_tracker.uaf.reading, 1_000);
    }
    (svc, dev, ledger)
}

fn step(svc: &EngineService, selected: usize, landed: bool, stable: bool, at: u64) -> bool {
    svc.runtime_bridge().step_chosen(&picture(Some(selected), landed), &mapper(), stable, &AppConfig::default(), at)
}

#[test]
fn the_chosen_training_starts_once_when_its_card_is_seen_selected() {
    let (svc, dev, _ledger) = chosen_two(2, UafConsultationKind::None);
    for (selected, landed, stable) in [(0, true, true), (2, false, true), (2, true, false)] {
        assert!(step(&svc, selected, landed, stable, 1_100));
        assert_eq!(dev.inputs(), 0);
    }
    assert!(step(&svc, 2, true, true, 1_300));
    assert_eq!(dev.inputs(), 1);
    let tx = svc.snapshot().active_consumable.unwrap();
    assert_eq!((tx.kind, tx.action_key.as_str()), (ConsumableKind::CommitTraining, "turn-5-action-2"));
    // The ordinary steps await the receipt from here on.
    assert!(!step(&svc, 2, true, true, 1_350));
    assert_eq!(dev.inputs(), 1);
}

#[test]
fn anything_changed_since_the_choice_returns_to_the_full_reading() {
    let refuse = |change: fn(&EngineService), at| {
        let (svc, dev, _ledger) = chosen_two(2, UafConsultationKind::None);
        change(&svc);
        assert!(!step(&svc, 2, true, true, at));
        assert!(svc.runtime.lock().unwrap().chosen.is_none());
        assert_eq!(dev.inputs(), 0);
        assert!(svc.snapshot().active_consumable.is_none());
    };
    refuse(|_| {}, 1_000 + SHOWN_MS);
    refuse(|svc| svc.set_run_status(SessionRunStatus::paused("User paused")), 1_300);
    refuse(|svc| svc.set_input_lease(InputLease::HudReadOnly), 1_300);
    refuse(|svc| svc.runtime.lock().unwrap().vision_tracker.uaf.reading.decided = None, 1_300);
    refuse(|svc| {
        let mut rt = svc.runtime.lock().unwrap();
        rt.chosen.as_mut().unwrap().identity.run_id = "other".into();
    }, 1_300);
}

#[test]
fn only_a_plain_training_the_model_named_is_followed() {
    for (slot, consultation) in [(3, UafConsultationKind::None), (2, UafConsultationKind::BlueToRed)] {
        let (svc, ..) = chosen_two(slot, consultation);
        assert!(svc.runtime.lock().unwrap().chosen.is_none());
    }
}

#[test]
fn changing_skill_preferences_discards_the_last_training_advice() {
    let (svc, dev, _ledger) = chosen_two(2, UafConsultationKind::None);
    assert!(svc.snapshot().latest_ai_advice.is_some());
    let mut cfg = svc.config_snapshot();
    cfg.skill_prefs.must_buy_skill_ids.push(200582);
    svc.update_config(cfg).unwrap();
    assert!(svc.snapshot().latest_ai_advice.is_none());
    assert_eq!(dev.inputs(), 0);
}
