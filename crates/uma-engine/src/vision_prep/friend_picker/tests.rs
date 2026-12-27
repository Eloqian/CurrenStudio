use super::*;
use crate::StateCommitter;
use crate::runtime_tests::{proposal, screen};
use crate::scenarios::{LegacyFilterState, PrepDeckState, PrepFlow, PrepObservation};
use crate::vision_prep::{
    bind_vision_prep_with_indexes,
    tests::{b, mk, paint_signature},
};
use uma_core::{ActionIntent, AppConfig, SceneId::PrepDeck, StateSource};

fn observe(
    cfg: &AppConfig,
    frame: &Frame,
    mapper: &ViewportMapper,
    controls: &ObservedControls,
    index: Option<&CardSignatureIndex>,
) -> PrepObservation {
    let game = StateCommitter::new("test", StateSource::Vision)
        .commit(proposal("support"))
        .unwrap();
    let scene = screen(PrepDeck);
    let mut ctx = ScenarioContext::new(&game, &scene, cfg, 0);
    bind_vision_prep_with_indexes(&mut ctx, frame, mapper, controls, None, None, index);
    ctx.prep
}

const GREEN: [u8; 4] = [100, 220, 30, 255];

#[test]
fn support_portrait_and_four_diamonds_work_without_title_or_level() {
    let index = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../resources/vision_refs/support_signatures.json"
    )))
    .unwrap();
    for (w, h) in [(720, 1280), (1080, 1920)] {
        let mapper = ViewportMapper::from_size(w, h).unwrap();
        let mut cfg = AppConfig::default();
        cfg.prep.borrow_card_id = Some(30184);
        cfg.prep.require_mlb_friend = true;
        let controls = ObservedControls {
            prep_ocr_boxes: vec![b("选择好友协助卡", [0.3, 0.04, 0.7, 0.08], w, h)],
            ..Default::default()
        };
        let cy = 0.2307 + 2.0 * ROW_PITCH;
        let dy = cy + BADGE_OFFSET;
        let mut marks: Vec<_> = (0..4)
            .map(|i| {
                let x = 0.0671 + f64::from(i) * 0.0157;
                let color = if i % 2 == 0 {
                    [20, 226, 242, 255]
                } else {
                    [245, 202, 20, 255]
                };
                ([x - 0.004, dy - 0.004, x + 0.004, dy + 0.004], color)
            })
            .collect();
        let render = |marks: &[([f64; 4], [u8; 4])]| {
            let mut frame = mk(w, h, marks);
            paint_signature(&mut frame, &mapper, portrait(cy), &index, 30184);
            frame
        };
        let frame = render(&marks);
        let obs = observe(&cfg, &frame, &mapper, &controls, Some(&index));
        assert_eq!(obs.observed_friend_supports.len(), 1);
        let row = &obs.observed_friend_supports[0];
        assert_eq!(
            (row.card_id, row.mlb, row.selected),
            (Some(30184), true, false)
        );
        // Nothing where the next row would be: the list ends here. A row nobody can name goes on.
        assert!(obs.friend_picker_scroll.is_none());
        let mut longer = render(&marks);
        paint_signature(&mut longer, &mapper, portrait(cy + ROW_PITCH), &index, 30188);
        assert!(observe(&cfg, &longer, &mapper, &controls, None).friend_picker_scroll.is_some());
        let blank = mk(w, h, &[]);
        let loading = observe(&cfg, &blank, &mapper, &controls, Some(&index));
        assert_eq!((loading.friend_picker_page_sig, loading.friend_picker_scroll.is_some()), (None, true));
        let mut nobody = controls.clone();
        nobody.prep_ocr_boxes.push(b("无符合筛选条件的协助卡", [0.3, 0.45, 0.7, 0.475], w, h));
        let nobody = observe(&cfg, &blank, &mapper, &nobody, Some(&index));
        assert_eq!((nobody.friend_picker_page_sig.as_deref(), nobody.friend_picker_scroll.is_some()), (Some(""), false));
        assert!(matches!(PrepFlow::decide(PrepDeck, &cfg.prep, &obs, 0),
            ActionIntent::Tap { x, y, .. } if (x, y) == row.target));
        // Half a scroll with no OCR except the header. Recover the shifted row from its badge.
        let mut shifted = marks.clone();
        for (r, _) in &mut shifted {
            r[1] -= 0.05;
            r[3] -= 0.05;
        }
        let mut scrolled = mk(w, h, &shifted);
        paint_signature(&mut scrolled, &mapper, portrait(cy - 0.05), &index, 30184);
        let mid = observe(&cfg, &scrolled, &mapper, &controls, Some(&index));
        assert_eq!(mid.observed_friend_supports.len(), 1);
        assert_eq!(mid.observed_friend_supports[0].card_id, Some(30184));
        assert!(mid.observed_friend_supports[0].mlb);
        marks.pop();
        let partial = observe(&cfg, &render(&marks), &mapper, &controls, Some(&index));
        assert!(!partial.observed_friend_supports[0].mlb);

        marks.extend([
            ([0.03, cy - 0.03, 0.05, cy + 0.03], GREEN),
            ([0.93, cy - 0.03, 0.95, cy + 0.03], GREEN),
        ]);
        let highlighted = observe(&cfg, &render(&marks), &mapper, &controls, Some(&index));
        assert!(highlighted.observed_friend_supports[0].selected);
    }
}

#[test]
fn preset_arrows_wait_for_new_number_and_dots_identify_the_active_deck() {
    let (w, h) = (720, 1280);
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let mut cfg = AppConfig::default();
    cfg.prep.deck_preset = Some(2);
    let arrow_regions = [
        ([0.025, 0.43, 0.06, 0.46], GREEN),
        ([0.94, 0.43, 0.975, 0.46], GREEN),
    ];
    let frame = mk(w, h, &arrow_regions);
    let page = |frame: &Frame, preset: &str| {
        let controls = ObservedControls {
            continue_button: Some((340, 1080)),
            prep_ocr_boxes: vec![
                b(preset, [0.35, 0.18, 0.65, 0.2], w, h),
                b("已关注", [0.74, 0.6, 0.83, 0.62], w, h),
            ],
            ..Default::default()
        };
        observe(&cfg, frame, &mapper, &controls, None)
    };
    let mut state = PrepDeckState::default();
    let next = |state: &mut PrepDeckState, obs: &_| {
        PrepFlow::decide_with_state(
            PrepDeck,
            &cfg.prep,
            obs,
            0,
            &mut LegacyFilterState::default(),
            state,
        )
    };
    let mut obs = page(&frame, "1/10");
    assert_eq!(obs.observed_borrow_is_friend, Some(true));
    let action = next(&mut state, &obs);
    assert!(matches!(action, ActionIntent::Tap {x, ..} if x > 650));
    state.note_dispatched(obs.frame_id, &action);
    obs.frame_id += 1;
    assert!(matches!(next(&mut state, &obs), ActionIntent::Wait { .. }));
    let mut arrived = page(&frame, "编组 2");
    arrived.frame_id = obs.frame_id + 1;
    assert!(matches!(
        next(&mut state, &arrived),
        ActionIntent::Tap {
            x: 340,
            y: 1080,
            ..
        }
    ));

    let mut dots = arrow_regions.to_vec();
    for i in 0..10 {
        let x = 0.4000 + f64::from(i) * 0.02222;
        dots.push((
            [x - 0.005, 0.764, x + 0.005, 0.773],
            // Measured on recorded pages: the active dot and the brown ones beside it.
            if i == 2 { [156, 223, 24, 255] } else { [140, 72, 35, 255] },
        ));
    }
    let frame = mk(w, h, &dots);
    let third = page(&frame, "");
    assert_eq!(third.observed_deck_preset, Some(3));
    assert!(
        matches!(PrepFlow::decide(PrepDeck,&cfg.prep,&third,0), ActionIntent::Tap { x, .. } if x < 70)
    );
    // The dots count, not a name the player gave to the deck.
    for name in ["逃马速智", "卡组2", "卡组3"] {
        let renamed = page(&frame, name);
        assert_eq!(renamed.observed_deck_preset, Some(3), "{name}");
        assert_eq!(renamed.deck_preset_button, third.deck_preset_button);
    }
    // Two green dots while the page changes name no deck.
    dots[2 + 5].1 = [156, 223, 24, 255];
    assert_eq!(page(&mk(w, h, &dots), "逃马速智").observed_deck_preset, None);
}

/// The slot as recorded: a green plus on a white card.
#[test]
fn a_kept_deck_borrows_again_only_when_the_slot_is_visibly_empty() {
    let (w, h) = (720, 1280);
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let mut cfg = AppConfig::default();
    cfg.prep.preserve_current_parents_and_deck = true;
    cfg.prep.deck_preset = Some(5);
    let white = ([0.66, 0.42, 0.92, 0.60], [252, 252, 252, 255]);
    let plus = [
        ([0.770, 0.516, 0.815, 0.525], GREEN),
        ([0.785, 0.508, 0.800, 0.533], GREEN),
    ];
    let slot = |card_id| uma_vision::ObservedDeckSlot { slot: 0, card_id, limit_break: None, live_vector: None };
    let deck = |borrowed: Option<u32>| {
        std::array::from_fn(|i| uma_vision::ObservedDeckSlot {
            slot: i,
            ..slot(if i == 5 { borrowed } else { Some(30001 + i as u32) })
        })
    };
    let page = |frame: &Frame, borrowed| {
        let controls = ObservedControls {
            deck_slots: Some(deck(borrowed)),
            prep_ocr_boxes: vec![b("开始养成！", [0.4486, 0.8289, 0.6278, 0.8586], w, h)],
            ..Default::default()
        };
        observe(&cfg, frame, &mapper, &controls, None)
    };
    let decide = |obs: &_| PrepFlow::decide(PrepDeck, &cfg.prep, obs, 0);
    let empty = mk(w, h, &[white, plus[0], plus[1]]);
    assert!(matches!(decide(&page(&empty, None)),
        ActionIntent::Tap { x: 571, reason, .. } if reason == "open friend support picker"));
    // A card that is there but not known is not replaced.
    let unknown = mk(w, h, &[([0.66, 0.42, 0.92, 0.60], [120, 80, 60, 255])]);
    assert!(matches!(decide(&page(&unknown, None)), ActionIntent::Wait { .. }));
    let ready = mk(w, h, &[([0.43, 0.818, 0.715, 0.872], GREEN), ([0.45, 0.835, 0.63, 0.850], [30, 30, 30, 255])]);
    assert!(matches!(decide(&page(&ready, Some(30183))),
        ActionIntent::Tap { reason, .. } if reason == "start with current deck"));
}

#[test]
fn friend_slot_is_inside_a_pillarboxed_playfield() {
    let frame = mk(1920, 1080, &[]);
    let mapper = ViewportMapper::from_size(1920, 1080).unwrap();
    let controls = ObservedControls {
        continue_button: Some((990, 945)),
        ..Default::default()
    };
    let obs = observe(&AppConfig::default(), &frame, &mapper, &controls, None);
    assert_eq!(obs.friend_slot_button, Some(point(&mapper, 0.793, 0.515)));
    assert!(obs.friend_slot_button.unwrap().0 < (mapper.stage.x + mapper.stage.width) as i32);
}
