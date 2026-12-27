use super::mk;
use crate::{ShortenState, SkipSpeedState::*, chrome::*};

const WHITE: [u8; 4] = [249, 249, 249, 255];
const BROWN: [u8; 4] = [140, 80, 32, 255];
const GREEN: [u8; 4] = [140, 210, 32, 255];
const PINK: [u8; 4] = [255, 92, 156, 255];

#[test]
fn inset_headers_require_both_wings_continuity_and_clear_edges() {
    for (color, kind) in [
        (GREEN, ModalHeaderKind::UmaGreen),
        (PINK, ModalHeaderKind::PinkMilestone),
        ([230, 70, 38, 255], ModalHeaderKind::PinkMilestone),
    ] {
        let (frame, mapper) =
            mk(1080, 1920, &[([0.03, 0.415, 0.29, 0.455], color), ([0.71, 0.415, 0.97, 0.455], color)]);
        let hit = detect_modal_header(&frame, &mapper).unwrap();
        assert_eq!(hit.kind, kind);
        assert!((hit.bottom_norm - hit.top_norm - 0.040).abs() < 0.001);
        for band in [[0., 0.415, 1., 0.455], [0.05, 0.415, 0.95, 0.439], [0.05, 0.415, 0.72, 0.455]] {
            let (frame, mapper) = mk(540, 960, &[(band, color)]);
            assert!(detect_modal_header(&frame, &mapper).is_none());
        }
    }
    for (w, h) in [(1, 1), (1, 2), (4, 9)] {
        let (frame, mapper) = mk(w, h, &[]);
        assert!(detect_modal_header(&frame, &mapper).is_none());
    }
    let (frame, mapper) = mk(960, 540, &[([0.04, 0.2, 0.96, 0.25], GREEN)]);
    assert_eq!(probe_chrome(&frame, &mapper), ChromeFacts::default());
}

#[test]
fn ink_proves_off_and_dimmed_shorten_stays_unknown_without_ocr() {
    let mut paints = vec![
        ([0.715, 0.938, 0.945, 0.990], WHITE),
        ([0.74, 0.954, 0.768, 0.980], BROWN),
        ([0.87, 0.954, 0.894, 0.980], BROWN),
        ([0.25, 0.955, 0.690, 0.995], WHITE),
        ([0.29, 0.965, 0.34, 0.986], BROWN),
        ([0.41, 0.965, 0.43, 0.986], BROWN),
        ([0.54, 0.965, 0.61, 0.986], BROWN),
        ([0.08, 0.76, 0.90, 0.86], WHITE),
    ];
    let probe = |paints: &[([f64; 4], [u8; 4])]| {
        let (frame, mapper) = mk(540, 960, paints);
        probe_chrome(&frame, &mapper)
    };
    let facts = probe(&paints);
    let bar = facts.clear_career_bar().unwrap();
    assert!(bar.menu_tap.is_some());
    assert_eq!((bar.skip, bar.shorten), (Some(Off), Some(ShortenState::Off)));
    assert!(facts.dialogue_bubble.is_some());
    paints.extend([
        ([0.25, 0.955, 0.465, 0.995], GREEN),
        ([0.380, 0.962, 0.405, 0.988], WHITE),
        ([0.408, 0.962, 0.435, 0.988], [50, 130, 10, 255]),
        ([0.47, 0.955, 0.69, 0.995], [50, 120, 15, 255]),
    ]);
    let one = probe(&paints).career_bar.unwrap();
    assert_eq!((one.skip, one.shorten), (Some(OneX), None));
    paints.extend([
        ([0.408, 0.962, 0.435, 0.988], WHITE),
        ([0.47, 0.955, 0.69, 0.995], GREEN),
        ([0.032, 0.618, 0.968, 0.682], WHITE),
    ]);
    let two = probe(&paints);
    let bar = two.clear_career_bar().unwrap();
    assert_eq!((bar.skip, bar.shorten), (Some(TwoX), Some(ShortenState::On)));
    assert!(two.dialogue_bubble.is_none());
    paints.push(([0.04, 0.31, 0.96, 0.36], PINK));
    assert!(probe(&paints).clear_career_bar().is_none());
    paints.pop();
    paints.push(([0.71, 0.935, 0.95, 0.995], [233, 220, 206, 255]));
    let frosted = probe(&paints);
    assert!(frosted.career_bar.unwrap().menu_tap.is_none());
    assert!(!frosted.career_bar.unwrap().active_log_menu);
    assert!(frosted.clear_career_bar().is_none());
}

#[test]
fn disabled_controls_require_the_bubble_rim_and_down_arrow() {
    const MINT: [u8; 4] = [78, 212, 148, 255];
    for (w, h) in [(540, 960), (720, 1280), (1080, 1920), (2160, 3840)] {
        let mut paints = vec![
            ([0.08, 0.76, 0.90, 0.86], WHITE),
            ([0.18, 0.886, 0.80, 0.888], MINT),
            ([0.844, 0.879, 0.888, 0.887], MINT),
        ];
        let probe = |paints: &[([f64; 4], [u8; 4])]| {
            let (frame, mapper) = mk(w, h, paints);
            probe_chrome(&frame, &mapper)
        };
        assert!(probe(&paints).dialogue_bubble.is_none());
        paints.push(([0.859, 0.886, 0.874, 0.900], MINT));
        assert!(probe(&paints).dialogue_bubble.is_none());
        paints.extend([
            ([0.74, 0.954, 0.768, 0.980], BROWN),
            ([0.87, 0.954, 0.894, 0.980], BROWN),
            ([0.25, 0.955, 0.460, 0.995], WHITE),
            ([0.29, 0.965, 0.34, 0.986], BROWN),
            ([0.41, 0.965, 0.43, 0.986], BROWN),
        ]);
        let hit = probe(&paints);
        assert!(hit.clear_career_bar().is_none());
        assert!(hit.career_bar.and_then(|b| b.skip_tap).is_none());
        assert!(hit.dialogue_bubble.is_some());
        assert!(probe(&paints[1..]).dialogue_bubble.is_none());
        paints.push(([0.032, 0.618, 0.968, 0.682], WHITE));
        assert!(probe(&paints).dialogue_bubble.is_some());
        paints.push(([0.056, 0.630, 0.095, 0.661], GREEN));
        assert!(probe(&paints).dialogue_bubble.is_none());
        paints.pop();
        paints.remove(1);
        assert!(probe(&paints).dialogue_bubble.is_none());
    }
}

#[test]
fn cutscene_requires_a_single_inked_right_slot() {
    let mut icon = vec![(playback::SLOT_B, WHITE), ([0.875, 0.940, 0.897, 0.968], BROWN)];
    let probe = |paints: &[([f64; 4], [u8; 4])]| {
        let (frame, mapper) = mk(1080, 1920, paints);
        probe_cutscene_skip(&frame, &mapper)
    };
    assert!(probe(&icon).is_some());
    icon.push((playback::SLOT_A, WHITE));
    assert!(probe(&icon).is_none());
    assert!(probe(&icon[..1]).is_none());
    assert!(probe(&[(playback::SLOT_A, WHITE), ([0.752, 0.94, 0.774, 0.968], BROWN)]).is_none());
}

#[test]
fn the_arena_skip_button_is_not_the_cutscene_one() {
    let arena = [(playback::SLOT_ARENA, WHITE), ([0.886, 0.902, 0.908, 0.930], BROWN)];
    let (frame, mapper) = mk(720, 1280, &arena);
    assert!(playback::skip_icon_at(&frame, &mapper, playback::SLOT_ARENA).is_some());
    assert!(playback::skip_icon(&frame, &mapper).is_none());
    let (blank, mapper) = mk(720, 1280, &arena[..1]);
    assert!(playback::skip_icon_at(&blank, &mapper, playback::SLOT_ARENA).is_none());
}
