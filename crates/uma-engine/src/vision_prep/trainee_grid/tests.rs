use super::*;
use uma_vision::{AnchoredRegion, CARD_SIG_SIDE};

/// Reconstruct a test patch from the shipped zero-mean descriptor. No
/// screenshot or source artwork is required.
pub(crate) fn paint_signature(
    frame: &mut Frame,
    mapper: &ViewportMapper,
    region: AnchoredRegion,
    index: &CardSignatureIndex,
    id: u32,
) {
    let v = index.entry_vectors(id).next().unwrap();
    let rect = region.pixels(mapper).unwrap();
    let bytes = std::sync::Arc::make_mut(&mut frame.bytes);
    let side = CARD_SIG_SIDE;
    for y in 0..rect.height {
        for x in 0..rect.width {
            let i = (y as usize * side / rect.height as usize) * side
                + x as usize * side / rect.width as usize;
            let offset = (((rect.y + y) * frame.width + rect.x + x) * 4) as usize;
            for c in 0..3 {
                bytes[offset + c] =
                    (128.0 + 1100.0 * v[c * side * side + i]).clamp(0.0, 255.0) as u8;
            }
        }
    }
}

use crate::StateCommitter;
use crate::runtime_tests::{proposal, screen};
use crate::scenarios::{LegacyFilterState, PrepDeckState, PrepFlow, PrepObservation};
use crate::vision_prep::{
    bind_vision_prep_with_indexes,
    tests::{mk},
};
use uma_core::{ActionIntent, AppConfig, StateSource};
use uma_vision::card_matcher::trainee_card;

/// One row of the list. Its first gold line is at `top`, in canonical pixels.
pub(crate) fn paint_row(
    frame: &mut Frame,
    mapper: &ViewportMapper,
    top: f64,
    index: &CardSignatureIndex,
    cards: &[(usize, u32)],
) {
    for col in 0..TRAINEE_COLUMNS {
        for side in trainee_card(top, col).0 {
            let r = side.pixels(mapper).unwrap();
            let bytes = std::sync::Arc::make_mut(&mut frame.bytes);
            for (y, x) in (r.y..r.y + r.height).flat_map(|y| (r.x..r.x + r.width).map(move |x| (y, x))) {
                bytes[((y * frame.width + x) * 4) as usize..][..3].copy_from_slice(&[255, 204, 66]);
            }
        }
    }
    for &(col, id) in cards {
        paint_signature(frame, mapper, trainee_card(top, col).1, index, id);
    }
}

pub(crate) fn card_center(mapper: &ViewportMapper, top: f64, col: usize) -> (i32, i32) {
    crate::vision_prep::rect_center(trainee_card(top, col).1.pixels(mapper).unwrap())
}

fn near(a: (i32, i32), b: (i32, i32)) -> bool {
    a.0.abs_diff(b.0) <= 1 && a.1.abs_diff(b.1) <= 1
}

fn trainee_index() -> CardSignatureIndex {
    serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../resources/vision_refs/trainee_signatures.json"
    )))
    .unwrap()
}

#[test]
fn scroll_select_and_go_on_with_only_the_requested_outfit() {
    let index = trainee_index();
    let mut cfg = AppConfig::default();
    cfg.prep.trainee_id = Some(100201);
    let game = StateCommitter::new("test", StateSource::Vision)
        .commit(proposal("grid"))
        .unwrap();
    let mut state = PrepDeckState::default();
    let (w, h) = (960, 1280);
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let mut next = |scene, frame: &Frame, header| {
        let scr = screen(scene);
        let mut ctx = ScenarioContext::new(&game, &scr, &cfg, 0);
        let controls = ObservedControls {
            observed_uma_id: header,
            continue_button: Some((500, 1100)),
            ..Default::default()
        };
        bind_vision_prep_with_indexes(
            &mut ctx,
            frame,
            &mapper,
            &controls,
            None,
            Some(&index),
            None,
        );
        let intent = PrepFlow::decide_with_state(
            scene,
            &cfg.prep,
            &ctx.prep,
            0,
            &mut LegacyFilterState::default(),
            &mut state,
        );
        state.note_dispatched(frame.frame_id, &intent);
        (ctx.prep, intent)
    };

    let mut frame = mk(w, h, &[]);
    paint_row(&mut frame, &mapper, 669.0, &index, &[(0, 100101)]);
    let (obs, action) = next(SceneId::PrepTrainee, &frame, Some(100101));
    assert!(obs.trainee_grid.is_some_and(|g| g.hits.is_empty() && !g.unread));
    assert!(matches!(action, ActionIntent::Swipe { x1, x2, y1, y2, .. } if x1 == x2 && (470..=490).contains(&x1) && y1 > y2));

    // The list came to rest at another height.
    let mut frame = mk(w, h, &[]);
    paint_row(&mut frame, &mapper, 702.0, &index, &[(0, 100101)]);
    paint_row(&mut frame, &mapper, 859.0, &index, &[(4, 100201)]);
    let center = card_center(&mapper, 859.0, 4);
    frame.frame_id = 2;
    let (_, action) = next(SceneId::PrepTrainee, &frame, Some(100101));
    assert!(matches!(action, ActionIntent::Wait { .. }), "{action:?}");
    frame.frame_id += 1;
    let (_, action) = next(SceneId::PrepTrainee, &frame, Some(100101));
    assert!(matches!(action, ActionIntent::Tap { x, y, .. } if near((x, y), center)), "{action:?}");

    frame.frame_id += 1;
    let (obs, action) = next(SceneId::PrepTrainee, &frame, Some(100201));
    assert_eq!(obs.observed_trainee_id, Some(100201));
    assert!(matches!(
        action,
        ActionIntent::Tap {
            x: 500,
            y: 1100,
            ..
        }
    ));

    let confirm_portrait = AnchoredRegion {
        corners: [0.055, 0.24, 0.215, 0.33],
        zone: uma_core::AnchorZone::Scale,
    };
    let mut confirm = mk(w, h, &[]);
    paint_signature(&mut confirm, &mapper, confirm_portrait, &index, 100201);
    confirm.frame_id = 5;
    // The last page is judged by the router, and only for a session that never saw this list.
    for (header, read) in [(Some(100101), None), (Some(100201), Some(100201))] {
        let (obs, _) = next(SceneId::PrepConfirm, &confirm, header);
        assert_eq!(obs.observed_trainee_id, read);
    }
}

#[test]
fn blank_and_ambiguous_cells_are_no_hits_and_a_card_seen_twice_is_two() {
    let mut index = trainee_index();
    let mapper = ViewportMapper::from_size(360, 720).unwrap();
    let mut frame = mk(360, 720, &[]);
    assert!(
        scan_trainee_grid(&frame, &mapper, &index)
            .page_signature
            .is_empty()
    );
    paint_row(&mut frame, &mapper, 825.0, &index, &[(0, 100201), (1, 100201)]);
    let mut cfg = AppConfig::default();
    cfg.prep.trainee_id = Some(100201);
    let game = StateCommitter::new("test", StateSource::Vision)
        .commit(proposal("dup"))
        .unwrap();
    let scr = screen(SceneId::PrepTrainee);
    let mut ctx = ScenarioContext::new(&game, &scr, &cfg, 0);
    bind_vision_prep_with_indexes(
        &mut ctx,
        &frame,
        &mapper,
        &ObservedControls::default(),
        None,
        Some(&index),
        None,
    );
    let grid = ctx.prep.trainee_grid.unwrap();
    assert_eq!(grid.hits.iter().map(|(place, _)| *place).collect::<Vec<_>>(), [0, 1]);
    assert_eq!(usize::from(grid.page_limit), index.entries.len().div_ceil(TRAINEE_COLUMNS));
    let vector = index.entry_vectors(100201).next().unwrap().to_vec();
    index
        .entries
        .push(uma_vision::CardSignature { id: 100101, vector });
    assert!(scan_trainee_grid(&frame, &mapper, &index).cells.iter().all(|c| c.card_id.is_none()));
}

fn grid(page: &str, top: i32, hits: &[(usize, (i32, i32))]) -> Option<TraineeGrid> {
    let later = ListSwipe { from: (20, 80), to: (20, 50), duration_ms: 450 };
    Some(TraineeGrid { page: page.into(), top, hits: hits.to_vec(), unread: false, later, page_limit: 36 })
}

struct Choice {
    state: PrepDeckState,
    progress: bool,
}

impl Choice {
    fn new() -> Self {
        Self { state: PrepDeckState::default(), progress: false }
    }

    fn step(&mut self, frame_id: u64, header: Option<u32>, trainee_grid: Option<TraineeGrid>) -> ActionIntent {
        let cfg = uma_core::PrepConfig { trainee_id: Some(100201), ..Default::default() };
        let obs = PrepObservation {
            frame_id,
            observed_trainee_id: header,
            trainee_grid,
            confirm_button: Some((9, 9)),
            ..Default::default()
        };
        let mut filter = LegacyFilterState::default();
        let intent =
            PrepFlow::decide_with_state(SceneId::PrepTrainee, &cfg, &obs, 0, &mut filter, &mut self.state);
        self.progress = self.state.note_dispatched(frame_id, &intent);
        intent
    }
}

fn taps(intent: &ActionIntent, at: (i32, i32)) -> bool {
    matches!(intent, ActionIntent::Tap { x, y, .. } if (*x, *y) == at)
}

#[test]
fn a_card_that_shows_another_name_is_left_for_the_next_one() {
    let page = || grid("a", 5, &[(3, (3, 3)), (7, (7, 7))]);
    let mut choice = Choice::new();
    assert!(taps(&choice.step(1, Some(100101), page()), (3, 3)));
    assert!(matches!(choice.step(2, Some(100101), page()), ActionIntent::Wait { .. }));
    assert!(matches!(choice.step(5, Some(100202), page()), ActionIntent::Wait { .. }));
    assert!(taps(&choice.step(14, Some(100202), page()), (7, 7)));
    // The right name ends the search.
    assert!(taps(&choice.step(20, Some(100201), page()), (9, 9)));

    // With no card left on the page the list goes on, and a refused card stays refused.
    let mut choice = Choice::new();
    let page = || grid("a", 5, &[(3, (3, 3))]);
    assert!(taps(&choice.step(1, Some(100101), page()), (3, 3)));
    assert!(matches!(choice.step(14, Some(100202), page()), ActionIntent::Swipe { y1: 80, .. }));
    assert!(choice.progress);
    assert!(matches!(choice.step(15, Some(100202), page()), ActionIntent::Wait { .. }));
    assert!(matches!(choice.step(40, Some(100202), page()), ActionIntent::Swipe { y1: 50, .. }));
}

#[test]
fn a_lost_tap_is_sent_once_more_and_an_unreadable_name_is_looked_at_again() {
    let page = || grid("a", 5, &[(3, (3, 3))]);
    let mut choice = Choice::new();
    assert!(taps(&choice.step(1, Some(100101), page()), (3, 3)));
    assert!(matches!(choice.step(40, Some(100101), page()), ActionIntent::Wait { .. }));
    assert!(taps(&choice.step(41, Some(100101), page()), (3, 3)));
    // Two taps changed nothing, so this is the card of the trainee already selected.
    assert!(matches!(choice.step(81, Some(100101), page()), ActionIntent::Swipe { .. }));

    let mut choice = Choice::new();
    assert!(taps(&choice.step(1, None, page()), (3, 3)));
    assert!(taps(&choice.step(41, None, page()), (3, 3)));
    assert!(matches!(choice.step(81, None, page()), ActionIntent::Wait { .. }));
    assert!(taps(&choice.step(90, Some(100201), page()), (9, 9)));
}

#[test]
fn a_covered_card_gets_a_moment_and_a_list_out_of_sight_is_no_missing_trainee() {
    let mut choice = Choice::new();
    let covered = || grid("a|~1", 5, &[]).map(|g| TraineeGrid { unread: true, ..g });
    assert!(matches!(choice.step(1, None, covered()), ActionIntent::Wait { .. }));
    assert!(taps(&choice.step(4, None, grid("a|b", 5, &[(1, (1, 1))])), (1, 1)));
    let mut choice = Choice::new();
    assert!(matches!(choice.step(1, None, covered()), ActionIntent::Wait { .. }));
    assert!(matches!(choice.step(13, None, covered()), ActionIntent::Swipe { .. }));

    let mut choice = Choice::new();
    for frame in [1, 40, 41, 400] {
        assert!(matches!(choice.step(frame, None, None), ActionIntent::Wait { .. }));
    }
}

#[test]
fn settled_edge_rewinds_once_and_each_scan_is_bounded() {
    let mut choice = Choice::new();
    let mut step = |id, page: u8, top| choice.step(id, None, grid(&page.to_string(), top, &[]));
    assert!(matches!(step(1, 1, 5), ActionIntent::Swipe { y1: 80, .. }));
    // Moving, at rest but unchanged, and at the end of the list.
    for (frame, top) in [(2, 9), (3, 5), (12, 5)] {
        assert!(matches!(step(frame, 1, top), ActionIntent::Wait { .. }));
    }
    assert!(matches!(step(15, 1, 5), ActionIntent::Swipe { y1: 50, .. }));
    let mut frame = 15;
    for page in 2..=36 {
        frame += 2;
        assert!(matches!(step(frame - 1, page, 5), ActionIntent::Wait { .. }));
        assert!(matches!(step(frame, page, 5), ActionIntent::Swipe { y1: 50, .. }));
    }
    step(frame + 1, 37, 5);
    assert!(matches!(step(frame + 2, 37, 5), ActionIntent::Stop { .. }));
}
