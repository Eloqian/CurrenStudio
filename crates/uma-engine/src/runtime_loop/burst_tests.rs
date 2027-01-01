use super::*;
use crate::{ObservedControls, StateProposal, VisionObservationValidity};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use uma_core::{DeviceError, DeviceInfo, PixelFormat};
use uma_vision::{ObservedTileDetail, UafRoiLayout, VisionTurnObservation};

#[derive(Default)]
pub(in crate::runtime_loop) struct Taps(AtomicUsize);

impl Taps {
    pub(in crate::runtime_loop) fn inputs(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}

impl uma_core::DevicePort for Taps {
    fn device_info(&self) -> DeviceInfo { unreachable!() }
    fn capture_frame(&self) -> Result<Frame, DeviceError> { unreachable!() }
    fn tap_device_px(&self, _: i32, _: i32) -> Result<(), DeviceError> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> { unreachable!() }
    fn press_key(&self, _: i32) -> Result<(), DeviceError> { unreachable!() }
}

/// Removes the ledger once the session is gone.
pub(in crate::runtime_loop) struct Ledger(std::path::PathBuf);

impl Drop for Ledger {
    fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); }
}

pub(in crate::runtime_loop) fn layout() -> UafRoiLayout {
    serde_json::from_str(include_str!("../../../../resources/vision_refs/uaf_roi_layout.json")).unwrap()
}

pub(in crate::runtime_loop) fn mapper() -> ViewportMapper {
    ViewportMapper::from_size(720, 1280).unwrap()
}

/// A red training page. `landed` draws the failure bubble over the selected card.
pub(in crate::runtime_loop) fn picture(selected: Option<usize>, landed: bool) -> Frame {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let frame_id = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut bytes = vec![230u8; 720 * 1280 * 4];
    let mut fill = |x: usize, y: usize, w: usize, h: usize, rgb: [u8; 3]| for y in y..y + h {
        for x in x..x + w { bytes[(y * 720 + x) * 4..][..3].copy_from_slice(&rgb); }
    };
    fill(100, 232, 310, 46, [250, 90, 80]);
    if let Some(slot) = selected {
        let x = 49 + slot * 1275 / 10;
        fill(x, 980, 110, 30, [250, 90, 80]);
        if landed { fill(x, 912, 110, 44, [0, 145, 240]); }
    }
    Frame { frame_id, width: 720, height: 1280, format: PixelFormat::Rgba8, captured_at_ms: frame_id, bytes: bytes.into() }
}

type Jobs = Receiver<Frame>;
type Results = Sender<(Frame, Vec<OcrTextBox>)>;

fn reader() -> (ReadAhead, Jobs, Results) {
    let ((jobs, queue), (results, done)) = (channel(), channel());
    (ReadAhead { jobs, done }, queue, results)
}

fn sweep(slots: &[usize]) -> Sweep {
    Sweep {
        board: Board { instance: "test".into(), epoch: uma_core::SourceEpoch(1), run_id: "run".into(), turn: 5, consulted: 0 },
        slots: slots.into(), tapped_ms: 0, retapped: false, previous: None, unread: Vec::new(),
    }
}

/// `t` tap of a slot, `w` wait, `d` done.
fn look(s: &mut Sweep, r: &ReadAhead, shown: Option<usize>, landed: bool, at: u64) -> (char, usize) {
    match s.look(&picture(shown, landed), &mapper(), &layout(), r, true, at) {
        Next::Tap(slot) => ('t', slot),
        Next::Wait => ('w', 0),
        Next::Done => ('d', 0),
    }
}

#[test]
fn a_settled_preview_is_photographed_and_the_next_one_tapped() {
    let (r, queue, _results) = reader();
    let mut s = sweep(&[1, 3]);
    assert_eq!(look(&mut s, &r, Some(0), true, 50).0, 'w');
    assert_eq!(look(&mut s, &r, Some(1), false, 100).0, 'w');
    assert_eq!(look(&mut s, &r, Some(1), true, 150).0, 'w');
    assert!(queue.try_recv().is_err());
    assert_eq!(look(&mut s, &r, Some(1), true, 200), ('t', 3));
    // The picture before the tap cannot vouch for the next training.
    assert_eq!(look(&mut s, &r, Some(1), true, 250).0, 'w');
    assert_eq!(look(&mut s, &r, Some(3), true, 300).0, 'w');
    assert_eq!(look(&mut s, &r, Some(3), true, 350).0, 'w');
    assert_eq!(queue.try_iter().count(), 2);
    // Both pictures are still being read.
    assert_eq!((s.slots.len(), s.unread.len()), (0, 2));
    s.unread.clear();
    assert_eq!(look(&mut s, &r, Some(3), true, 400).0, 'd');
}

#[test]
fn a_preview_that_never_settles_is_photographed_after_the_limit() {
    let (r, queue, _results) = reader();
    let mut s = sweep(&[1, 3]);
    assert_eq!(look(&mut s, &r, Some(1), false, UNSETTLED_MS - 1).0, 'w');
    assert_eq!(look(&mut s, &r, Some(1), false, UNSETTLED_MS), ('t', 3));
    assert_eq!(queue.try_iter().count(), 1);
}

#[test]
fn a_lost_tap_is_repeated_once_and_then_given_up() {
    let (r, queue, _results) = reader();
    let mut s = sweep(&[1, 3]);
    assert_eq!(look(&mut s, &r, Some(0), true, RETAP_MS - 1).0, 'w');
    assert_eq!(look(&mut s, &r, Some(0), true, RETAP_MS), ('t', 1));
    assert_eq!(look(&mut s, &r, Some(0), true, RETAP_MS + 500).0, 'w');
    assert_eq!(look(&mut s, &r, Some(0), true, GIVE_UP_MS).0, 'd');
    assert!(queue.try_recv().is_err());
}

#[test]
fn an_unknown_selection_is_never_tapped_and_finished_pictures_are_kept() {
    let (r, _queue, _results) = reader();
    let mut s = sweep(&[1, 3]);
    assert_eq!(look(&mut s, &r, None, false, UNSETTLED_MS - 1).0, 'w');
    assert_eq!(look(&mut s, &r, None, false, UNSETTLED_MS).0, 'd');
    let mut s = sweep(&[1, 3]);
    s.unread.push((7, 1));
    assert_eq!(look(&mut s, &r, None, false, RETAP_MS).0, 'w');
    assert_eq!(look(&mut s, &r, None, false, RETAP_MS + GIVE_UP_MS - 1).0, 'w');
    assert_eq!(look(&mut s, &r, None, false, RETAP_MS + GIVE_UP_MS).0, 'd');
}

#[test]
fn a_reader_that_ended_hands_over_to_the_ordinary_steps() {
    let (r, queue, _results) = reader();
    drop(queue);
    assert_eq!(look(&mut sweep(&[1, 3]), &r, Some(1), false, UNSETTLED_MS).0, 'd');
}

pub(in crate::runtime_loop) fn session(turn: u16) -> (EngineService, Arc<Taps>, Ledger) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let name = format!("burst-{}-{}.jsonl", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    let ledger = Ledger(std::env::temp_dir().join(name));
    let svc = EngineService::new(AppConfig::default());
    let dev = Arc::new(Taps::default());
    svc.attach_device(dev.clone(), &ledger.0).unwrap();
    let game = svc.commit_vision(StateProposal {
        run_id: "run".into(), source: StateSource::Vision, source_epoch: svc.snapshot().source_epoch,
        scenario: ScenarioKind::Uaf, scene: SceneId::Training, turn, max_turn: 78, input_rev: 1,
        vital: 70, mood: 4, skill_pt: 50, five_status: [300; 5], has_illness: false,
        conversion_phase: "ok".into(), conversion_ready: true, validity: Some(VisionObservationValidity::ALL),
    }).unwrap();
    svc.set_input_lease(InputLease::Auto);
    svc.set_run_status(SessionRunStatus::Running);
    let mut rt = svc.runtime.lock().unwrap();
    rt.uaf_layout = Some(Arc::new(layout()));
    rt.vision_tracker.observe_frame(
        &game.identity.instance_id, game.identity.source_epoch, &game.identity.run_id, ScenarioKind::Uaf,
        SceneId::CultivationLobby, &ObservedControls {
            hud_turn: Some(VisionTurnObservation { turn: Some(turn), vital_pct: Some(80.), ..Default::default() }),
            illness: Some(false), ..Default::default()
        },
    );
    drop(rt);
    (svc, dev, ledger)
}

/// The observer names the training by its picture, as the real one does.
fn read_pictures(svc: &EngineService, date: Option<u16>) {
    svc.set_frame_observer(Some(Arc::new(move |frame, mapper, _, _| ObservedControls {
        hud_turn: Some(VisionTurnObservation { turn: date, ..Default::default() }),
        selected_tile_detail: uma_vision::uaf_selected_training(frame, mapper, &layout()).map(|slot| ObservedTileDetail {
            slot, stat_gains: [Some(2); 5], skill_pt_gain: Some(5), fail_rate: Some(0), ..Default::default()
        }),
        ..Default::default()
    })));
}

fn begin(svc: &EngineService, slot: usize, at: u64) -> bool {
    let mut rt = svc.runtime.lock().unwrap();
    let rt = &mut *rt;
    let tap = ActionIntent::Tap { x: 1, y: 1, reason: format!("preview training slot {slot}") };
    rt.burst.begin(&tap, &rt.vision_tracker, at);
    rt.burst.sweep.is_some()
}

fn step(svc: &EngineService, frame: &Frame, at: u64) -> bool {
    svc.runtime_bridge().step_burst(frame, &mapper(), at)
}

fn swept(svc: &EngineService) -> u8 {
    svc.runtime.lock().unwrap().vision_tracker.bundle.as_ref().unwrap().swept_mask
}

#[test]
fn a_reading_is_stored_under_the_training_its_picture_names() {
    // A picture of another page, and one whose date does not belong to this turn, are dropped.
    for (date, shot, stored) in [(5, Some(1), 0b10), (5, None, 0), (6, Some(1), 0), (5, Some(2), 0)] {
        let (svc, dev, _ledger) = session(5);
        let (r, queue, results) = reader();
        svc.runtime.lock().unwrap().burst.reader = Some(r);
        read_pictures(&svc, Some(date));
        assert!(begin(&svc, 1, 0));
        assert!(step(&svc, &picture(Some(1), false), UNSETTLED_MS));
        assert_eq!(dev.inputs(), 1);
        let mut taken = queue.try_recv().unwrap();
        let id = taken.frame_id;
        taken = picture(shot, true);
        taken.frame_id = id;
        results.send((taken, Vec::new())).unwrap();
        assert!(step(&svc, &picture(Some(1), true), UNSETTLED_MS + 50));
        assert_eq!(swept(&svc), stored);
        let report = svc.export_diagnostics();
        assert_eq!(report["career"]["current"]["page"]["previews"][1].is_object(), stored != 0);
        let contact = &report["career"]["recent_inputs"][0];
        assert_eq!(contact["kind"], "tap");
        assert_eq!(contact["result"], "sent");
        assert_eq!(svc.runtime.lock().unwrap().vision_tracker.bundle.as_ref().unwrap().turn, 5);
    }
}

#[test]
fn a_partial_burst_and_the_next_live_picture_share_only_current_rewards() {
    for change in ["none", "receipt", "picture"] {
        let (svc, dev, _ledger) = session(5);
        let (r, queue, results) = reader();
        let game = svc.committer.read().unwrap().latest().unwrap().clone();
        {
            let mut rt = svc.runtime.lock().unwrap();
            rt.burst.reader = Some(r);
            rt.vision_tracker.bundle.as_mut().unwrap().target_mask = 2;
            rt.vision_tracker.uaf.history.cards_left = Some(3);
            rt.vision_tracker.uaf.history.training_colors = [Some(uma_core::UafSportColor::Red); 5];
        }
        let mut page = ObservedControls {
            selected_training: Some(1),
            selected_tile_detail: Some(ObservedTileDetail {
                slot: 1, stat_gains: [Some(2); 5], fail_rate: Some(0), ..Default::default()
            }), ..Default::default()
        };
        let mut early = page.clone();
        if change == "picture" {
            early.uaf.training = Some(uma_vision::UafTrainingObservation {
                consultations_remaining: Some(2), training_colors: [Some(uma_core::UafSportColor::Blue); 5], ..Default::default()
            });
        }
        svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| early.clone())));
        assert!(begin(&svc, 1, 0));
        assert!(step(&svc, &picture(Some(1), false), UNSETTLED_MS));
        results.send((queue.try_recv().unwrap(), Vec::new())).unwrap();
        if change == "receipt" {
            svc.runtime.lock().unwrap().vision_tracker.uaf.history.consulted_steps_this_turn += 1;
        }
        let live = picture(Some(1), true);
        assert!(!step(&svc, &live, UNSETTLED_MS + 10));
        let mut rt = svc.runtime.lock().unwrap();
        let rt = &mut *rt;
        let tracker = &mut rt.vision_tracker;
        assert!(tracker.bundle.as_ref().unwrap().tiles[1].is_none());
        let tile = page.selected_tile_detail.as_mut().unwrap();
        tile.stat_gains[3] = None;
        tile.skill_pt_gain = Some(12);
        let (_, recorded) = rt.vision_sweeper.step(&game, SceneId::Training, live.frame_id, 800, &page, tracker, Default::default());
        assert_eq!(recorded, change == "none", "{change}");
        assert_eq!(dev.inputs(), 0);
    }
}

#[test]
fn a_late_reading_of_an_ended_sweep_is_ignored() {
    let (svc, _dev, _ledger) = session(5);
    let (r, queue, results) = reader();
    svc.runtime.lock().unwrap().burst.reader = Some(r);
    read_pictures(&svc, Some(5));
    assert!(begin(&svc, 1, 0));
    assert!(step(&svc, &picture(Some(1), false), UNSETTLED_MS));
    svc.runtime.lock().unwrap().invalidate_selections();
    results.send((queue.try_recv().unwrap(), Vec::new())).unwrap();
    assert!(begin(&svc, 2, 1_000));
    assert!(step(&svc, &picture(Some(0), true), 1_050));
    assert_eq!(swept(&svc), 0);
}

#[test]
fn a_pause_or_a_new_turn_ends_the_sweep_without_a_tap() {
    for pause in [true, false] {
        let (svc, dev, _ledger) = session(5);
        let (r, queue, _results) = reader();
        svc.runtime.lock().unwrap().burst.reader = Some(r);
        assert!(begin(&svc, 1, 0));
        if pause {
            svc.set_run_status(SessionRunStatus::paused("User paused"));
        } else {
            svc.runtime.lock().unwrap().vision_tracker.bundle.as_mut().unwrap().turn = 6;
        }
        assert!(!step(&svc, &picture(Some(1), true), UNSETTLED_MS));
        assert!(svc.runtime.lock().unwrap().burst.sweep.is_none());
        assert!(queue.try_recv().is_err());
        assert_eq!(dev.inputs(), 0);
    }
}

#[test]
fn a_board_is_tried_twice_and_a_consultation_deals_a_new_one() {
    let (svc, dev, _ledger) = session(5);
    let (r, _queue, _results) = reader();
    svc.runtime.lock().unwrap().burst.reader = Some(r);
    for round in 0..u64::from(TRIES) {
        let at = round * 10_000;
        assert!(begin(&svc, 1, at));
        // Giving up returns the frame to the ordinary sweep.
        assert!(!step(&svc, &picture(None, false), at + UNSETTLED_MS));
    }
    assert!(!begin(&svc, 1, 50_000));
    svc.runtime.lock().unwrap().vision_tracker.uaf.history.consulted_steps_this_turn = 1;
    assert!(begin(&svc, 1, 60_000));
    assert_eq!(dev.inputs(), 0);
}

#[test]
fn a_lost_tap_for_the_only_open_training_is_repeated() {
    let (svc, dev, _ledger) = session(5);
    let (r, queue, results) = reader();
    svc.runtime.lock().unwrap().burst.reader = Some(r);
    svc.runtime.lock().unwrap().vision_tracker.bundle.as_mut().unwrap().swept_mask = 0b1_1101;
    read_pictures(&svc, Some(5));
    assert!(begin(&svc, 1, 0));
    assert!(step(&svc, &picture(Some(0), true), RETAP_MS - 1));
    assert_eq!(dev.inputs(), 0);
    assert!(step(&svc, &picture(Some(0), true), RETAP_MS));
    assert_eq!(dev.inputs(), 1);
    // The card is selected now, so it is photographed and not tapped again.
    for at in [RETAP_MS + 100, RETAP_MS + 150] {
        assert!(step(&svc, &picture(Some(1), true), at));
    }
    results.send((queue.try_recv().unwrap(), Vec::new())).unwrap();
    // Nothing is left to photograph. The ordinary steps go on with the frame.
    assert!(!step(&svc, &picture(Some(1), true), RETAP_MS + 200));
    assert_eq!((swept(&svc), dev.inputs()), (0b1_1111, 1));
}

/// Photographs training 1, taps training 3 and finishes the first reading.
fn reading_done_while_the_next_tap_is_out() -> (EngineService, Arc<Taps>, Ledger, Jobs) {
    let (svc, dev, ledger) = session(5);
    let (r, queue, results) = reader();
    svc.runtime.lock().unwrap().burst.reader = Some(r);
    svc.runtime.lock().unwrap().vision_tracker.bundle.as_mut().unwrap().swept_mask = 0b1_0101;
    read_pictures(&svc, Some(5));
    assert!(begin(&svc, 1, 0));
    assert!(step(&svc, &picture(Some(1), false), UNSETTLED_MS));
    assert_eq!(dev.inputs(), 1);
    results.send((queue.try_recv().unwrap(), Vec::new())).unwrap();
    svc.runtime.lock().unwrap().burst.sweep.as_mut().unwrap().tapped_ms = 1_000;
    (svc, dev, ledger, queue)
}

#[test]
fn a_repeat_tap_waits_for_a_picture_taken_after_the_reading() {
    // The game answered meanwhile, or the tap was really lost.
    for (selected, inputs) in [(3, 1), (1, 2)] {
        let (svc, dev, _ledger, _queue) = reading_done_while_the_next_tap_is_out();
        assert!(step(&svc, &picture(Some(1), true), 1_000 + RETAP_MS));
        assert_eq!((swept(&svc), dev.inputs()), (0b1_0111, 1));
        assert!(step(&svc, &picture(Some(selected), false), 1_050 + RETAP_MS));
        assert_eq!(dev.inputs(), inputs, "{selected}");
    }
}

#[test]
fn the_wait_for_an_answer_starts_at_the_tap() {
    const READING_MS: u64 = 40;
    let (svc, dev, _ledger, _queue) = reading_done_while_the_next_tap_is_out();
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| {
        std::thread::sleep(std::time::Duration::from_millis(READING_MS));
        ObservedControls::default()
    })));
    svc.runtime.lock().unwrap().burst.sweep.as_mut().unwrap().slots = vec![3, 1];
    // Training 3 is photographed on the frame that also brings the reading.
    let at = 1_000 + UNSETTLED_MS;
    assert!(step(&svc, &picture(Some(3), false), at));
    assert_eq!(dev.inputs(), 2);
    let tapped = svc.runtime.lock().unwrap().burst.sweep.as_ref().unwrap().tapped_ms;
    assert!(tapped >= at + READING_MS, "{tapped}");
}

/// A burst can finish reading a training before the hint has moved off the bar.
/// Leave that slot available to the normal sweep.
#[test]
fn a_burst_cannot_close_a_training_over_an_unread_scenario_bond() {
    let (svc, dev, _ledger) = session(2);
    let index: uma_vision::CardSignatureIndex =
        serde_json::from_str(include_str!("../../../../resources/vision_refs/partner_portrait_signatures.json")).unwrap();
    let face = index.entry_vectors(104).next().unwrap().to_vec();
    {
        let mut rt = svc.runtime.lock().unwrap();
        let ids = [30173, 30010, 30178, 30179, 30183, 30187];
        rt.partner_index = Some(Arc::new(index));
        rt.vision_tracker.deck_slots = std::array::from_fn(|slot| Some(uma_vision::ObservedDeckSlot {
            slot, card_id: Some(ids[slot]), limit_break: Some(4), live_vector: None,
        }));
        rt.vision_tracker.uaf.deck_seen = true;
    }
    for bond_pct in [None, Some(8)] {
        let portrait = face.clone();
        svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| ObservedControls {
            selected_tile_detail: Some(ObservedTileDetail {
                slot: 2, stat_gains: [Some(2); 5], skill_pt_gain: Some(5), fail_rate: Some(0),
                partners: vec![uma_vision::ObservedPartner {
                    occupied: true, portrait_vector: Some(portrait.clone()), bond_pct, ..Default::default()
                }], ..Default::default()
            }), ..Default::default()
        })));
        svc.runtime_bridge().record_shot(2, &picture(Some(2), true), &mapper(), Vec::new());
        assert_eq!(swept(&svc), if bond_pct.is_none() { 0 } else { 1 << 2 });
        assert_eq!(svc.runtime.lock().unwrap().vision_tracker.card_bonds[8], bond_pct);
    }
    assert_eq!(dev.inputs(), 0);
}

/// The first read of the power page lacked the power card's bond, including
/// during a second sweep. The next frame on that very page showed it.
#[test]
fn a_late_specialty_bond_reaches_the_search_without_another_tap() {
    use crate::{PartnerReferences, vision_sweep::SweepAction};
    let (svc, dev, ledger) = session(10);
    let db = crate::runtime_tests::packaged_cards();
    let game = svc.committer.read().unwrap().latest().unwrap().clone();
    let ids = [30188, 20008, 30179, 30187, 30178, 30183];
    let index: uma_vision::CardSignatureIndex =
        serde_json::from_str(include_str!("../../../../resources/vision_refs/partner_portrait_signatures.json")).unwrap();
    let partner = |slot: usize, bond_pct| uma_vision::ObservedPartner {
        occupied: true, card_type: Some(db.card_type(ids[slot] as i32).unwrap() as u8),
        portrait_vector: Some(index.entry_vectors(ids[slot]).next().unwrap().to_vec()),
        bond_pct, has_hint: Some(true), ring: Some(false), ..Default::default()
    };
    let page = ObservedControls {
        hud_turn: Some(VisionTurnObservation { turn: Some(10), ..Default::default() }),
        selected_training: Some(2),
        selected_tile_detail: Some(ObservedTileDetail {
            slot: 2, stat_gains: [1, 9, 22, 1, 0].map(Some), skill_pt_gain: Some(13), fail_rate: Some(0),
            vital_delta_pct: Some(-17.), partners: vec![partner(5, None), partner(1, Some(53))],
            ..Default::default()
        }), ..Default::default()
    };
    {
        let mut rt = svc.runtime.lock().unwrap();
        rt.card_db = Some(db.clone());
        rt.partner_index = Some(Arc::new(index));
        let v = &mut rt.vision_tracker;
        v.deck_slots = std::array::from_fn(|slot| Some(uma_vision::ObservedDeckSlot {
            slot, card_id: Some(ids[slot]), limit_break: Some(if slot == 0 { 2 } else { 4 }), live_vector: None,
        }));
        v.uaf.deck_seen = true;
        v.card_bonds[..6].copy_from_slice(&[45, 53, 63, 58, 59, 64].map(Some));
        v.bundle.as_mut().unwrap().swept_mask = 31;
        let tile = crate::follow::FollowMissing::new("training_preview", Some(2), true);
        v.look_again(&v.reading_plan(&[tile], None, None), uma_core::SceneId::Training);
        let b = v.bundle.as_mut().unwrap();
        (b.lobby_vital_pct, b.max_vital, b.mood) = (Some(65.625), Some(104), Some(5));
        v.uaf.history.tile_level_gains[2] = Some(6);
        v.uaf.history.training_colors[2] = Some(uma_core::UafSportColor::Yellow);
    }
    let early = page.clone();
    svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| early.clone())));
    let shot = picture(Some(2), true);
    svc.runtime_bridge().record_shot(2, &shot, &mapper(), Vec::new());
    let mut rt = svc.runtime.lock().unwrap();
    let rt = &mut *rt;
    let refs = PartnerReferences { cards: Some(db), portraits: rt.partner_index.as_deref(), deck_seen: true };
    let v = &mut rt.vision_tracker;
    let swept = v.bundle.as_ref().unwrap().swept_mask;
    let (waiting, _) = rt.vision_sweeper.step(&game, SceneId::Training, shot.frame_id + 1, 500, &page, v, refs);
    let mut clear = page;
    clear.selected_tile_detail.as_mut().unwrap().partners[0].bond_pct = Some(71);
    let (action, captured) = rt.vision_sweeper.step(&game, SceneId::Training, shot.frame_id + 2, 600, &clear, v, refs);
    let (input, needs) = v.assemble_uaf_input(&Default::default(), None, Some(db), Default::default()).unwrap();
    let tile = input.tiles[2].unwrap();
    assert!(tile.card_multiplier.is_some(), "{:?}", needs.raw);
    assert!(!tile.shining);
    assert_eq!((swept, v.card_bonds[5], input.cards[5].friendship), (0b11011, Some(71), Some(71)));
    assert!(matches!(waiting, SweepAction::Wait(_)) && matches!(action, SweepAction::Done) && captured);
    assert!(v.bundle.as_ref().unwrap().sweep_complete);
    assert!(!needs.items.iter().any(|m| m.slot == Some(2) && m.code.starts_with("training_")), "{:?}", needs.items);
    assert_eq!(dev.inputs(), 0);
    assert!(std::fs::read(&ledger.0).unwrap_or_default().is_empty());
}
