//! A stopped career continues from whatever page the next start finds.
use super::*;
use crate::vision_uaf_state::{PendingUafAction, PendingUafActionKind};
use crate::{ExecutionError, SessionRunStatus};
use uma_core::{ActionIntent, ConsumableKind, DeviceError, DeviceInfo, DevicePort};
use uma_vision::{ScreenSnapshot, UafLobbyObservation, UafTrainingObservation};

pub(super) const SWAP: &str = "uaf-consult-old-run-t38-rem2-red-to-blue-pre-ryrbb";

pub(super) struct Accepting;
impl DevicePort for Accepting {
    fn device_info(&self) -> DeviceInfo { unreachable!() }
    fn capture_frame(&self) -> Result<Frame, DeviceError> { unreachable!() }
    fn tap_device_px(&self, _: i32, _: i32) -> Result<(), DeviceError> { Ok(()) }
    fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> { Ok(()) }
    fn press_key(&self, _: i32) -> Result<(), DeviceError> { Ok(()) }
}

fn attach(dir: &Temp) -> EngineService {
    let e = EngineService::new(AppConfig::default());
    e.attach_device(Arc::new(Accepting), &dir.0.join("ledger.jsonl")).unwrap();
    e
}

pub(super) fn dispatch(e: &EngineService, kind: ConsumableKind, key: &str) {
    let origin = e.commit_vision(crate::runtime_tests::proposal("old-run")).unwrap().identity;
    let screen = ScreenSnapshot { frame_id: 1, scene: SceneId::Training, confidence: 1., stable: true };
    let intent = ActionIntent::ConsumableTap {
        x: 1, y: 2, consumable: kind, action_key: key.into(), reason: key.into(),
    };
    let sent: Result<(), ExecutionError> = e.executor.lock().unwrap().as_mut().unwrap()
        .execute(&e.committer.read().unwrap(), &origin, &screen, &intent);
    sent.unwrap();
}

/// A session that died with this action pending, started again.
fn restart(dir: &Temp, kind: ConsumableKind, key: &str) -> EngineService {
    dispatch(&attach(dir), kind, key);
    let e = attach(dir);
    e.try_set_run_status(SessionRunStatus::Running).unwrap();
    assert!(pending(&e));
    e
}

pub(super) fn pending(e: &EngineService) -> bool {
    e.snapshot().active_consumable.is_some()
}

fn intent(e: &EngineService) -> ActionIntent {
    e.snapshot().latest_flow_intent.unwrap()
}

pub(super) fn tap_at(e: &EngineService) -> Option<(i32, i32)> {
    match intent(e) {
        ActionIntent::Tap { x, y, .. } => Some((x, y)),
        _ => None,
    }
}

#[test]
fn a_pending_training_never_blocks_a_start_and_settles_on_the_next_page() {
    use SceneId::*;
    for (scene, turn, settles) in [
        (Training, Some(38), false),
        (Training, None, false),
        (Training, Some(39), true),
        (CultivationLobby, Some(39), true),
        (CultivationLobby, Some(38), true),
        // Another career was started by hand.
        (CultivationLobby, Some(2), true),
        (CultivationLobby, None, false),
        (EventChoice, None, true),
        (SkillPurchase, None, true),
        (RaceResult, None, true),
        (SystemModal, None, false),
        (ConnectionError, None, false),
    ] {
        let dir = Temp::new();
        let e = restart(&dir, ConsumableKind::CommitTraining, "turn-38-action-1");
        let mut page = hud(38);
        page.hud_turn.as_mut().unwrap().turn = turn;
        feed(&e, scene, None, page);
        assert_eq!(pending(&e), !settles, "{scene:?} {turn:?}");
        // A lost connection has its own owner.
        assert!(scene == ConnectionError || e.snapshot().run_status == SessionRunStatus::Running, "{scene:?}");
    }
}

#[test]
fn a_training_page_with_the_old_date_asks_the_lobby() {
    let dir = Temp::new();
    let e = restart(&dir, ConsumableKind::CommitTraining, "turn-38-action-1");
    feed(&e, SceneId::Training, None, ObservedControls { dismiss_notice: Some((7, 8)), ..hud(38) });
    assert_eq!(tap_at(&e), Some((7, 8)), "{:?}", intent(&e));
    feed(&e, SceneId::CultivationLobby, None, hud(38));
    assert!(!pending(&e));
}

#[test]
fn story_after_a_pending_training_is_advanced_by_the_next_start() {
    use crate::capture_loop::FrameStability;
    use uma_vision::chrome::ChromeFacts;
    for (kind, key, advances) in [
        (ConsumableKind::CommitTraining, "turn-38-action-1", true),
        (ConsumableKind::UseAlarmClock, "alarm-38-1", false),
    ] {
        let dir = Temp::new();
        dispatch(&attach(&dir), kind, key);
        let e = attach(&dir);
        if e.try_set_run_status(SessionRunStatus::Running).is_err() {
            *e.run_status.write().unwrap() = SessionRunStatus::Running;
        }
        e.set_frame_observer(Some(Arc::new(|_, _, _, _| Default::default())));
        let hook = e.settled_hook_with_hint();
        for frame_id in 1..=2 {
            let frame = Frame {
                frame_id, captured_at_ms: frame_id, width: 90, height: 160,
                format: PixelFormat::Rgba8, bytes: vec![242; 90 * 160 * 4].into(),
            };
            let chrome = Some(ChromeFacts { cutscene_skip: Some((20, 21)), ..Default::default() });
            hook(&frame, &ViewportMapper::from_size(90, 160).unwrap(),
                FrameStability { settled: true, animation_probe: false, chrome },
                Some((SceneId::Unknown, None)), e.handoff_generation());
        }
        assert_eq!(tap_at(&e) == Some((20, 21)), advances, "{:?}", intent(&e));
        assert!(pending(&e));
    }
}

#[test]
fn the_same_session_still_needs_the_next_date() {
    let dir = Temp::new();
    let e = attach(&dir);
    e.try_set_run_status(SessionRunStatus::Running).unwrap();
    dispatch(&e, ConsumableKind::CommitTraining, "turn-38-action-1");
    feed(&e, SceneId::CultivationLobby, None, hud(38));
    assert!(pending(&e));
    e.try_set_run_status(SessionRunStatus::paused("User paused")).unwrap();
    e.try_set_run_status(SessionRunStatus::Running).unwrap();
    feed(&e, SceneId::CultivationLobby, None, hud(38));
    feed(&e, SceneId::EventChoice, None, hud(38));
    assert!(!pending(&e));
}

#[test]
fn a_pending_swap_settles_on_the_live_count() {
    let training = |turn, n| {
        let mut c = hud(turn);
        c.uaf.training = Some(UafTrainingObservation { consultations_remaining: n, ..Default::default() });
        c
    };
    let lobby = |turn, n| {
        let mut c = hud(turn);
        c.uaf.lobby = Some(UafLobbyObservation { consultations_remaining: n, ..Default::default() });
        c
    };
    for (scene, page, settles) in [
        (SceneId::Training, training(38, Some(1)), true),
        (SceneId::Training, training(38, Some(2)), true),
        (SceneId::Training, training(38, None), false),
        (SceneId::Training, training(38, Some(3)), false),
        (SceneId::CultivationLobby, lobby(38, Some(1)), true),
        (SceneId::CultivationLobby, lobby(38, None), false),
        (SceneId::CultivationLobby, lobby(39, None), true),
        (SceneId::UafConsultation, hud(38), false),
    ] {
        let dir = Temp::new();
        let e = restart(&dir, ConsumableKind::UseScenarioItem, SWAP);
        feed(&e, scene, None, page);
        assert_eq!(pending(&e), !settles, "{scene:?}");
        assert!(!settles || !e.runtime.lock().unwrap().router.uaf.has_pending());
    }
}

#[test]
fn a_lost_swap_confirmation_is_closed_and_settled_by_the_page_behind_it() {
    use uma_core::UafSportColor::*;
    let page = |is_confirm_submodal| {
        let mut c = hud(38);
        c.uaf.consultation = Some(uma_vision::UafConsultationObservation {
            modal_visible: true, is_confirm_submodal, remaining: Some(2),
            current_board: [Red, Yellow, Red, Blue, Blue].map(Some),
            after_board: [Blue, Yellow, Blue, Blue, Blue].map(Some),
            confirm_button: is_confirm_submodal.then_some((60, 90)), cancel_button: Some((20, 90)),
            ..Default::default()
        });
        c
    };
    let dir = Temp::new();
    let e = attach(&dir);
    e.try_set_run_status(SessionRunStatus::Running).unwrap();
    dispatch(&e, ConsumableKind::UseScenarioItem, SWAP);
    feed(&e, SceneId::CultivationLobby, None, hud(38));
    let identity = e.snapshot().game.unwrap().identity;
    {
        let mut rt = e.runtime.lock().unwrap();
        assert!(rt.router.uaf.plan_consultation(
            "old-run", 38, uma_core::UafConsultationKind::RedToBlue, 2, [Red, Yellow, Red, Blue, Blue], 0));
        rt.router.uaf.note_dispatched(SWAP);
        // The whole turn was read before the swap was chosen.
        let swap = uma_core::UafAction::Train { slot: 0, consultation: uma_core::UafConsultationKind::RedToBlue };
        rt.vision_tracker.uaf.reading.bind(&identity.run_id, 38, 0);
        rt.vision_tracker.uaf.reading.decided = Some(crate::vision_uaf_reading::Decided::fixture(identity, swap));
    }
    let closed = (0..70).any(|_| {
        feed(&e, SceneId::UafConsultation, Some(uma_vision::UAF_SUBPAGE_CONSULT_CONFIRM), page(true));
        assert!(matches!(intent(&e), ActionIntent::Wait { .. } | ActionIntent::Tap { .. }), "{:?}", intent(&e));
        tap_at(&e).is_some()
    });
    assert!(closed && pending(&e), "{:?}", intent(&e));
    assert!(matches!(intent(&e), ActionIntent::Tap { x: 20, y: 90, ref reason }
        if reason == "close the dialog to settle the last swap"), "{:?}", intent(&e));
    // The game may take a few pictures to close it. The tap is not repeated at once.
    feed(&e, SceneId::UafConsultation, Some(uma_vision::UAF_SUBPAGE_CONSULT_CONFIRM), page(true));
    assert_eq!(tap_at(&e), None);
    feed(&e, SceneId::UafConsultation, None, page(false));
    assert!(!pending(&e));
    let rt = e.runtime.lock().unwrap();
    assert!(!rt.router.uaf.has_pending());
    assert_eq!(rt.vision_tracker.uaf.history.consulted_steps_this_turn, 0);
}

#[test]
fn real_spending_still_needs_a_review_before_a_start() {
    for (kind, key) in [
        (ConsumableKind::PurchaseSkill, "vision-skill-buy-r-38-r0-batch201902:180-sp500"),
        (ConsumableKind::UseAlarmClock, "alarm-38-1"),
        (ConsumableKind::RerollFactor, "tp-reroll-1-2-30"),
        (ConsumableKind::UseStaminaItem, "prep-tp-carrot-30-tp30-12"),
        (ConsumableKind::UseScenarioItem, "daily-parfait-1"),
    ] {
        let dir = Temp::new();
        dispatch(&attach(&dir), kind, key);
        let e = attach(&dir);
        assert_eq!(e.try_set_run_status(SessionRunStatus::Running).unwrap_err(), "consumable receipt pending", "{key}");
        for scene in [SceneId::CultivationLobby, SceneId::EventChoice, SceneId::Home] {
            feed(&e, scene, None, hud(39));
        }
        assert!(pending(&e), "{key}");
    }
    // Dailies and tools spend on their own and cannot see a career page.
    let dir = Temp::new();
    dispatch(&attach(&dir), ConsumableKind::CommitTraining, "turn-38-action-1");
    let e = attach(&dir);
    assert!(e.start_daily_suite(None).is_err() && e.control_tool("story").is_err());
}

#[test]
fn saving_settings_or_pausing_keeps_a_committed_training() {
    let train = PendingUafActionKind::Train {
        slot: 1, color: None, training_colors: [None; 5], level_gains: [None; 5],
        fail_rate: Some(0), stat_before: None, friend_on_tile: None,
    };
    for (kind, survives_pause) in [(train, true), (PendingUafActionKind::Rest, false)] {
        let e = EngineService::new(AppConfig::default());
        let action = Some(PendingUafAction { turn1: 38, kind });
        let kept = || e.runtime.lock().unwrap().vision_tracker.uaf.history.pending_action.clone();
        e.runtime.lock().unwrap().vision_tracker.uaf.history.pending_action.clone_from(&action);
        e.update_config(AppConfig::default()).unwrap();
        assert_eq!(kept(), action);
        e.try_set_run_status(SessionRunStatus::paused("User paused")).unwrap();
        assert_eq!(kept().is_some(), survives_pause);
    }
}

#[test]
fn a_file_from_another_release_restores_what_it_has() {
    let dir = Temp::new();
    save(&dir, 3);
    let mut record: serde_json::Value = serde_json::from_slice(&fs::read(dir.file()).unwrap()).unwrap();
    for (key, value) in [("scenario", "uaf".into()), ("is_ai_jiao", true.into()), ("gm_levels", serde_json::json!([null, null, null]))] {
        record[key] = value;
    }
    record["uaf_history"]["friend_guyou_effective"] = false.into();
    record["uaf_history"].as_object_mut().unwrap().remove("friend_badge_seen");
    record.as_object_mut().unwrap().remove("is_qie_zhe");
    record.as_object_mut().unwrap().remove("zhong_ma_blue");
    fs::write(dir.file(), record.to_string()).unwrap();
    let e = dir.engine();
    feed(&e, SceneId::CultivationLobby, None, hud(3));
    assert_eq!(e.runtime.lock().unwrap().vision_tracker.uma_id, Some(100201));
    drop(e);

    record["scenario"] = "larc".into();
    fs::write(dir.file(), record.to_string()).unwrap();
    let e = dir.engine();
    assert!(!dir.file().exists());
    assert_eq!(fs::read_to_string(dir.file().with_extension("json.bak")).unwrap(), record.to_string());
    feed(&e, SceneId::CultivationLobby, None, hud(3));
    assert_eq!(e.runtime.lock().unwrap().vision_tracker.uma_id, None);
}

#[test]
fn a_start_on_an_open_picker_or_race_page_closes_it_first() {
    let list = |is_race_day| uma_vision::ObservedRaceList {
        current_fans: None, goal_fans_remaining: None, is_race_day, selected_preview_name: None,
        cards: Vec::new(), unread_card: false, enter_button: None, back_button: Some((3, 4)), list_rect_px: None, scroll_strip_px: None,
    };
    let outing = ObservedControls {
        continue_button: Some((9, 9)),
        outing: uma_vision::ObservedOutingModal {
            buttons: vec![(0, (9, 9))], trainee_tap: Some((9, 9)), cancel: Some((3, 4)), ..Default::default()
        },
        ..Default::default()
    };
    let race = |day| ObservedControls { race_list: Some(list(day)), ..Default::default() };
    for (scene, page) in [(SceneId::Outing, outing), (SceneId::RaceEntry, race(false)), (SceneId::RaceEntry, race(true))] {
        let dir = Temp::new();
        let e = attach(&dir);
        e.try_set_run_status(SessionRunStatus::Running).unwrap();
        feed(&e, scene, None, page);
        assert_eq!(tap_at(&e), Some((3, 4)), "{scene:?} {:?}", intent(&e));
    }
    // With the date known, a race day has nothing else to read or choose.
    let dir = Temp::new();
    let e = attach(&dir);
    e.try_set_run_status(SessionRunStatus::Running).unwrap();
    feed(&e, SceneId::CultivationLobby, None, hud(24));
    feed(&e, SceneId::RaceEntry, None, race(true));
    assert!(matches!(intent(&e), ActionIntent::Wait { ref reason, .. } if reason == "await unique goal race card"), "{:?}", intent(&e));
}

#[test]
fn an_unknown_deck_is_read_from_the_menu_and_the_turn_goes_on() {
    use crate::vision_prep::tests::{b, mk};
    use uma_vision::{AnchoredRegion, CardSignature, CardSignatureIndex};
    const GREEN: [u8; 4] = [140, 210, 32, 255];
    // The scenario title pushes the cards and the trainee down.
    const DOWN: f64 = 0.0741;
    let (w, h) = (720, 1280);
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let art = |slot: usize| {
        let x = 0.0725 + slot as f64 * 0.1510;
        [x, 0.5217 + DOWN, x + 0.1, 0.5779 + DOWN]
    };
    let mut paints = vec![([0.02, 0.025, 0.98, 0.073], GREEN), ([0.09, 0.14 + DOWN, 0.15, 0.19 + DOWN], [210, 80, 40, 255])];
    for slot in 0..6 {
        let [l, t, r, bottom] = art(slot);
        let (cx, cy) = ((l + r) / 2., (t + bottom) / 2.);
        let dark = [30, 30, 30, 255];
        let halves: &[[f64; 4]] = &match slot {
            0 => vec![[l, t, cx, bottom]],
            1 => vec![[cx, t, r, bottom]],
            2 => vec![[l, t, r, cy]],
            3 => vec![[l, cy, r, bottom]],
            4 => vec![[l, t, cx, cy], [cx, cy, r, bottom]],
            _ => vec![[cx, t, r, cy], [l, cy, cx, bottom]],
        };
        paints.extend(halves.iter().map(|&area| (area, dark)));
    }
    // Empty limit break marks are grey, filled ones cyan.
    paints.push(([0.05, 0.579 + DOWN, 0.95, 0.603 + DOWN], [150, 150, 150, 255]));
    paints.push(([0.0629, 0.5945 + DOWN, 0.0849, 0.6020 + DOWN], [40, 200, 230, 255]));
    let mut formation = mk(w, h, &paints);
    formation.frame_id = 9_000_002;
    let sign = |id, corners| CardSignature {
        id, vector: CardSignature::from_region(&formation, &mapper,
            AnchoredRegion { corners, zone: uma_core::AnchorZone::Scale }).unwrap(),
    };
    let index = |entries| CardSignatureIndex { side: uma_vision::CARD_SIG_SIDE, entries, ..Default::default() };
    let supports = index((0..6).map(|slot| sign(IDS[slot], art(slot))).collect());
    let trainees = index(vec![sign(100201, [0.0837, 0.1317 + DOWN, 0.1959, 0.1948 + DOWN])]);
    let mut menu = mk(w, h, &[([0.02, 0.22, 0.98, 0.27], GREEN), ([0.55, 0.70, 0.95, 0.76], [100, 220, 30, 255])]);
    menu.frame_id = 9_000_001;
    let menu_labels = vec![
        b("菜单", [0.42, 0.23, 0.58, 0.26], w, h), b("放弃养成", [0.60, 0.40, 0.80, 0.43], w, h),
        b("编成信息", [0.15, 0.52, 0.35, 0.55], w, h), b("保存并退出", [0.62, 0.71, 0.88, 0.75], w, h),
        b("关闭", [0.20, 0.71, 0.35, 0.75], w, h),
    ];
    let formation_labels = vec![
        b("编成信息", [0.41, 0.04, 0.59, 0.06], w, h), b("养成优俊少女", [0.0444, 0.1711, 0.2097, 0.1914], w, h),
        b("协助卡", [0.0458, 0.5500, 0.1347, 0.5687], w, h), b("关闭", [0.45, 0.91, 0.55, 0.94], w, h),
    ];

    let centre = |b: &uma_vision::OcrTextBox| {
        let r = b.rect_px;
        Some(((r.x + r.width / 2) as i32, (r.y + r.height / 2) as i32))
    };
    let [open_formation, close_menu] = [2, 4].map(|i| centre(&menu_labels[i]));
    let close_formation = centre(&formation_labels[3]);
    let dir = Temp::new();
    let e = attach(&dir);
    let mut catalog = uma_brain::GameCatalog::default();
    catalog.set_trainee_cards_for_test(vec![uma_brain::CatalogCard {
        id: 100201, name: "[无声无瑕]".into(), character_id: 1002, nickname: "铃鹿".into(),
        character_name: Some("无声铃鹿".into()), card_type: None, rarity: None,
    }]);
    e.runtime.lock().unwrap().catalog = Some(Arc::new(catalog));
    let observer = crate::DefaultFrameObserver {
        support_index: Some(supports), trainee_index: Some(trainees), ..Default::default()
    }.attach(&e);
    e.try_set_run_status(SessionRunStatus::Running).unwrap();
    let lobby = || ObservedControls { career_menu_button: Some((80, 150)), training_entry: Some((40, 140)), ..hud(3) };
    feed(&e, SceneId::CultivationLobby, None, lobby());
    assert_eq!(tap_at(&e), Some((80, 150)), "{:?}", intent(&e));

    e.set_frame_observer(Some(observer));
    let show = |frame: &Frame, labels: Vec<uma_vision::OcrTextBox>, now| {
        e.runtime.lock().unwrap().cached_ocr_frame = Some((frame.clone(), Arc::new(labels)));
        e.runtime_bridge().step_observation_with_hint(
            frame, &mapper, true, None, now, Some((SceneId::CultivationLobby, None)));
        tap_at(&e)
    };
    assert_eq!(show(&menu, menu_labels.clone(), 1_000), open_formation, "{:?}", intent(&e));
    assert_eq!(show(&formation, formation_labels, 2_000), close_formation, "{:?}", intent(&e));
    {
        let rt = e.runtime.lock().unwrap();
        let v = &rt.vision_tracker;
        assert_eq!(v.uma_id, Some(100201));
        let read = v.deck_slots.each_ref().map(|s| s.as_ref().map(|s| (s.card_id, s.limit_break)));
        assert_eq!(read, std::array::from_fn(|i| Some((Some(IDS[i]), Some(if i == 0 { 2 } else { 0 })))));
    }
    // Back on the menu there is nothing left to open.
    menu.frame_id += 2;
    assert_eq!(show(&menu, menu_labels, 5_000), close_menu, "{:?}", intent(&e));
    feed(&e, SceneId::CultivationLobby, None, lobby());
    assert_eq!(tap_at(&e), Some((40, 140)), "{:?}", intent(&e));
}
