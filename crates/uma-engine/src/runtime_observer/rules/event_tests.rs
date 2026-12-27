use super::*;
use crate::{
    ScenarioContext, ScenarioRouter, StateCommitter, Watchdog,
    runtime_loop::pre_career::observed_event_decision,
    runtime_tests::{proposal, screen},
};
use uma_core::{
    ActionIntent, AnchorZone, AppConfig, EventRewardMode, PixelFormat, ScenarioKind, StateSource,
};
use uma_vision::{AnchoredRegion, HsvRange};

#[test]
fn padded_event_requires_every_row_and_reads_rank_only_from_this_prompt() {
    let mapper = ViewportMapper::from_size(90, 160).unwrap();
    let region = |top| AnchoredRegion {
        corners: [0.10, top, 0.90, top + 0.08],
        zone: AnchorZone::Scale,
    };
    let mut bytes = [255u8; 4].repeat(90 * 160);
    for line in bytes.as_chunks_mut::<{ 90 * 4 }>().0 {
        line[..30 * 4].fill(0);
    }
    let frame = Frame {
        frame_id: 1,
        captured_at_ms: 0,
        width: 90,
        height: 160,
        format: PixelFormat::Rgba8,
        bytes: bytes.into(),
    };
    let slot = |top| ButtonSpec {
        region: region(top),
        background: HsvRange {
            hue_deg: [0., 360.],
            saturation: [0., 0.1],
            value: [0.9, 1.],
        },
        min_coverage: 0.5,
        min_contrast: 0.5,
        expected_label: None,
    };
    let mut layout = RuleControlLayout {
        event_choice_span: Some(1..3),
        choice_slots: vec![slot(0.3), slot(0.5), slot(0.7)],
        event_race_rank: Some(region(0.1)),
        ..Default::default()
    };
    layout.choice_slots[0].expected_label = Some("padding".into());
    let boxes = [
        OcrTextBox {
            text: "第2名".into(),
            confidence: 0.99,
            rect_px: region(0.1).pixels(&mapper).unwrap(),
        },
        OcrTextBox {
            text: "last".into(),
            confidence: 0.99,
            rect_px: region(0.7).pixels(&mapper).unwrap(),
        },
    ];
    let read = |layout: &RuleControlLayout, labels: &[OcrTextBox]| {
        let mut controls = ObservedControls::default();
        layout.observe_event_choice(&mut controls, &frame, &mapper, labels, 0.9);
        controls
    };
    let complete = read(&layout, &boxes);
    assert_eq!(complete.event_row_count, Some(2));
    assert_eq!(complete.choice_labels, [(1, "last".to_string())]);
    // Every row has its text, a sure one where there is one.
    assert_eq!(complete.choice_texts, ["", "last"]);
    let mut faint = boxes.clone();
    faint[1].confidence = 0.6;
    let shown = read(&layout, &faint);
    assert_eq!((shown.choice_labels.len(), shown.choice_texts), (0, vec![String::new(), "last".into()]));
    let page = OcrTextBox { text: "协助卡事件".into(), confidence: 0.99, rect_px: region(0.02).pixels(&mapper).unwrap() };
    let title = RuleControlLayout { event_title: Some(region(0.1)), ..Default::default() };
    assert_eq!(read(&title, &[page]).event_owner, Some(uma_brain::EventOwner::Support));
    assert_eq!(complete.race.finish_rank, Some(2));
    assert_eq!(read(&layout, &boxes[1..]).race.finish_rank, None);
    layout.choice_slots[1].expected_label = Some("missing".into());
    let partial = read(&layout, &boxes);
    assert!(partial.choice_buttons.is_empty() && partial.event_row_count.is_none());
}

#[test]
fn catalog_free_safety_and_vitality_use_verified_turn_and_ordinals() {
    let mut cfg = AppConfig::default();
    let direct = uma_brain::EventAdvisor::advise(
        &uma_brain::GameCatalog::default(),
        &Default::default(),
        &cfg.events,
    );
    assert!(!direct.known && !direct.requires_observation());
    cfg.parity.event_reward_mode = EventRewardMode::AlwaysFirst;
    let mut game = StateCommitter::new("fixture", StateSource::Vision)
        .commit(proposal("event"))
        .unwrap();
    game.turn = 12;
    let mut c = ObservedControls {
        event_title_ocr: Some("安心针灸师登场".into()),
        event_row_count: Some(5),
        choice_buttons: (0..5).map(|i| (i, (1, 1))).collect(),
        ..Default::default()
    };
    let decide = |game: &crate::CommittedSnapshot, c: &ObservedControls, cfg: &AppConfig| {
        observed_event_decision(game, SceneId::EventChoice, c, None, &Default::default(), cfg).unwrap()
    };
    assert!(decide(&game, &ObservedControls::default(), &cfg).requires_observation());
    assert_eq!(decide(&game, &c, &cfg).select_index, Some(3));
    game.validity.as_mut().unwrap().turn = false;
    assert_eq!(decide(&game, &c, &cfg).select_index, Some(4));
    game.validity.as_mut().unwrap().turn = true;
    c.event_title_ocr = Some("新年的抱负".into());
    c.event_row_count = Some(3);
    c.choice_buttons.truncate(3);
    assert_eq!(decide(&game, &c, &cfg).select_index, Some(0));
    cfg.events.vitality_rules = true;
    for cap in [None, Some(120)] {
        c.observed_max_vital = cap;
        game.vital = 85;
        assert_eq!(decide(&game, &c, &cfg).select_index, Some(1));
        game.vital = 86;
        assert_eq!(decide(&game, &c, &cfg).select_index, Some(2));
    }
    c.observed_max_vital = None;
    c.choice_buttons[1].0 = 2;
    let deferred = decide(&game, &c, &cfg);
    assert!(deferred.requires_observation());
    {
        game.scenario = ScenarioKind::Uaf;
        let prompt = screen(SceneId::EventChoice);
        let mut ctx = ScenarioContext::new(&game, &prompt, &cfg, 0);
        ctx.event_decision = Some(&deferred);
        ctx.flow_input = c.as_flow_input();
        let mut router =
            ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0));
        assert!(matches!(
            router.decide(&ctx).intent,
            ActionIntent::Wait { .. }
        ));
    }
}
