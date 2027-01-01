//! Taps the game never took, page by page through the frame loop and the journal.
use super::*;
use crate::{AlarmControls, ObservedControls};
use uma_core::{DeviceError, DeviceInfo, DevicePort, RunningStyle};
use uma_vision::aptitude_status::TraineeStatus;
use uma_vision::factor_scan::FactorScroll;
use uma_vision::{ObservedFactorRow, ObservedFactorScreen, ObservedPaddock, UniversalScreenHit as Modal};
type Point = (i32, i32);

#[derive(Default)]
struct Phone {
    taps: Mutex<Vec<Point>>,
    swipes: Mutex<Vec<Point>>,
    launches: std::sync::atomic::AtomicUsize,
}

impl DevicePort for Phone {
    fn device_info(&self) -> DeviceInfo { unreachable!() }
    fn capture_frame(&self) -> Result<Frame, DeviceError> { unreachable!() }
    fn press_key(&self, _: i32) -> Result<(), DeviceError> { unreachable!() }
    fn tap_device_px(&self, x: i32, y: i32) -> Result<(), DeviceError> {
        self.taps.lock().unwrap().push((x, y));
        Ok(())
    }
    fn swipe_device_px(&self, x: i32, y: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> {
        self.swipes.lock().unwrap().push((x, y));
        Ok(())
    }
    fn relaunch_app(&self, _: &str) -> Result<(), DeviceError> {
        self.launches.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

struct Game {
    svc: EngineService,
    phone: Arc<Phone>,
    id: u64,
    turn: u16,
    dir: std::path::PathBuf,
}

impl Drop for Game {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Game {
    fn new(turn: u16, cfg: AppConfig) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir()
            .join(format!("uma-lost-tap-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        let svc = EngineService::new(cfg);
        let phone = Arc::new(Phone::default());
        svc.attach_device(phone.clone(), &dir.join("ledger.jsonl")).unwrap();
        svc.runtime.lock().unwrap().recovery.bind_app("org.example.app", 0);
        svc.set_input_lease(InputLease::Auto);
        svc.set_run_status(SessionRunStatus::Running);
        svc.runtime.lock().unwrap().ops = crate::OpsPolicyState::new(&Default::default(), 0); // runs on picture time
        Self { svc, phone, id: 0, turn, dir }
    }

    /// Shows one picture. Returns the touches it caused, a swipe by its start.
    fn show(&mut self, ms: u64, scene: SceneId, tag: Option<u16>, stable: bool, page: &ObservedControls) -> Vec<Point> {
        self.id += 1;
        let mut page = page.clone();
        page.hud_turn.get_or_insert_default().turn = Some(self.turn);
        self.svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| page.clone())));
        let shade = self.id as u8;
        let frame = Frame {
            frame_id: self.id, width: 540, height: 960, captured_at_ms: ms,
            format: uma_core::PixelFormat::Rgba8, bytes: vec![shade; 540 * 960 * 4].into(),
        };
        self.svc.runtime_bridge().step_observation_with_hint(
            &frame, &ViewportMapper::from_size(540, 960).unwrap(), stable, None, ms, Some((scene, tag)));
        let mut touches = std::mem::take(&mut *self.phone.taps.lock().unwrap());
        touches.append(&mut self.phone.swipes.lock().unwrap());
        touches
    }

    fn see(&mut self, ms: u64, scene: SceneId, page: &ObservedControls) -> Vec<Point> {
        self.show(ms, scene, None, true, page)
    }

    /// The page stands still, a picture a second. Nothing is touched and the spend stays open.
    fn still(&mut self, ms: std::ops::Range<u64>, scene: SceneId, page: &ObservedControls) {
        for ms in ms.step_by(1_000) {
            assert_eq!(self.see(ms, scene, page), [], "{ms}: {}", self.intent());
            assert_eq!(self.receipts().last(), Some(&None), "the server may still answer at {ms}");
        }
    }

    fn intent(&self) -> String {
        format!("{:?}", self.svc.snapshot().latest_flow_intent)
    }

    fn launches(&self) -> usize {
        self.phone.launches.load(Ordering::Relaxed)
    }

    /// Receipt of every spend, the open one last.
    fn receipts(&self) -> Vec<Option<String>> {
        let exec = self.svc.executor.lock().unwrap();
        let ledger = exec.as_ref().unwrap().ledger();
        ledger.history().iter().chain(ledger.active()).map(|tx| tx.receipt_note.clone()).collect()
    }

    /// The page stays as it was after a tap. It is due again only after the answer time.
    fn repeats(&mut self, at: u64, scene: SceneId, page: &ObservedControls, due: Point) -> u64 {
        for ms in [300, 1_200, 2_700] {
            assert_eq!(self.see(at + ms, scene, page), [], "{ms}: {}", self.intent());
        }
        assert_eq!(self.see(at + 3_400, scene, page), [due], "{}", self.intent());
        at + 3_400
    }
}

const CONFIRM: Point = (360, 880);
const NEXT: Point = (500, 110);
const PREV: Point = (40, 110);
const REROLL: Point = (160, 880);
const ACCEPT: Point = (400, 600);
const CANCEL: Point = (150, 600);

fn roll(index: Option<u8>, blue_stars: u8) -> ObservedFactorScreen {
    let mut card = ObservedFactorScreen {
        blue_stat: Some(1), blue_stars, red_tag: Some("mile".into()), red_stars: 2, green_stars: 2,
        confirm_tap: Some(CONFIRM), carousel_index: index, carousel_count: index.map(|_| 2),
        carousel_next_tap: index.map(|_| NEXT), carousel_prev_tap: index.map(|_| PREV),
        ..Default::default()
    };
    card.viewport.at_top = Some(true);
    card.viewport.at_bottom = Some(true);
    card
}

fn factors(card: ObservedFactorScreen) -> ObservedControls {
    ObservedControls { factor_screen: Some(card), ..Default::default() }
}

fn dialog(modal: Modal) -> ObservedControls {
    ObservedControls { factor_modal: Some(modal), ..Default::default() }
}

fn accept_dialog() -> ObservedControls {
    dialog(Modal::FactorConfirmAccept { tap: ACCEPT, cancel: CANCEL, tag: uma_vision::factor_scan::PROSE_CONFIRM_TAG })
}

#[test]
fn a_lost_tap_on_the_factor_list_is_sent_again() {
    use SceneId::FactorResult;
    let next = factors(ObservedFactorScreen { continue_tap: Some((9, 8)), ..Default::default() });
    let (first, second) = (factors(roll(Some(0), 3)), factors(roll(Some(1), 1)));
    let mut game = Game::new(78, AppConfig::default());
    assert_eq!(game.see(0, FactorResult, &next), [(9, 8)]);
    let at = game.repeats(0, FactorResult, &next, (9, 8));
    assert_eq!(game.see(at + 500, FactorResult, &first), [NEXT]);
    let at = game.repeats(at + 500, FactorResult, &first, NEXT);
    // This one lands. The old card is still on screen for a moment.
    assert_eq!(game.see(at + 300, FactorResult, &first), []);
    assert_eq!(game.see(at + 800, FactorResult, &second), [PREV]);
    let at = game.repeats(at + 800, FactorResult, &second, PREV);
    assert_eq!(game.see(at + 500, FactorResult, &first), [CONFIRM]);
    let at = game.repeats(at + 500, FactorResult, &first, CONFIRM);
    assert_eq!(game.see(at + 600, SceneId::FactorConfirm, &accept_dialog()), [ACCEPT]);
    assert_eq!(game.launches(), 0);
}

#[test]
fn a_lost_gesture_on_the_factor_list_is_sent_again() {
    use SceneId::FactorResult;
    let row = |name: &str| ObservedFactorRow { name: name.into(), stars: 1 };
    let mut folded = roll(None, 3);
    folded.white_factors = vec![row("a"), row("b")];
    folded.viewport.expand_tap = Some((270, 800));
    let mut top = folded.clone();
    top.viewport.expand_tap = None;
    top.viewport.at_bottom = Some(false);
    top.viewport.scroll = Some(FactorScroll { from: (270, 700), to: (270, 300), duration_ms: 400 });
    let mut end = top.clone();
    end.viewport.at_top = Some(false);
    end.viewport.at_bottom = Some(true);
    (end.blue_stat, end.blue_stars, end.red_tag, end.red_stars, end.green_stars) = (None, 0, None, 0, 0);
    end.white_factors = vec![row("b"), row("c")];
    let (folded, top, end) = (factors(folded), factors(top), factors(end));

    let mut game = Game::new(78, AppConfig::default());
    assert_eq!(game.see(0, FactorResult, &folded), [(270, 800)]);
    let at = game.repeats(0, FactorResult, &folded, (270, 800));
    assert_eq!(game.see(at + 500, FactorResult, &top), [(270, 700)]);
    let at = game.repeats(at + 500, FactorResult, &top, (270, 700));
    assert_eq!(game.see(at + 700, FactorResult, &end), [CONFIRM], "{}", game.intent());
    // The accepted list is not read again while the server answers.
    assert_eq!(game.see(at + 1_300, SceneId::FactorConfirm, &accept_dialog()), [ACCEPT]);
    for ms in [2_000, 4_500, 6_000] {
        assert_eq!(game.see(at + ms, FactorResult, &end), [], "{ms}: {}", game.intent());
    }

    // An earlier session left the list at its end.
    let mut game = Game::new(78, AppConfig::default());
    assert_eq!(game.see(0, FactorResult, &end), [(270, 300)]);
    let at = game.repeats(0, FactorResult, &end, (270, 300));
    assert_eq!(game.see(at + 700, FactorResult, &top), [(270, 700)]);
}

/// The list of a real career was longer than the page, and its blue factor had left the
/// page when it was accepted.
#[test]
fn a_three_star_factor_that_has_scrolled_away_is_reported_once_it_is_accepted() {
    use SceneId::{FactorConfirm, FactorResult};
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut cfg = AppConfig::default();
    cfg.ops.notifications.webhook_url = Some(format!("http://{}/x", listener.local_addr().unwrap()));
    cfg.ops.notifications.notify_3star_factor = true;
    let row = |name: &str, stars| ObservedFactorRow { name: name.into(), stars };
    let accept = |blue| {
        let mut top = roll(None, blue);
        top.white_factors = vec![row("a", 1), row("b", 3)];
        top.viewport.at_bottom = Some(false);
        top.viewport.scroll = Some(FactorScroll { from: (270, 700), to: (270, 300), duration_ms: 400 });
        let mut end = roll(None, 0);
        (end.blue_stat, end.red_tag, end.red_stars, end.green_stars) = (None, None, 0, 0);
        end.white_factors = vec![row("b", 3), row("c", 1)];
        end.viewport.at_top = Some(false);
        let mut game = Game::new(78, cfg.clone());
        assert_eq!(game.see(0, FactorResult, &factors(top)), [(270, 700)]);
        assert_eq!(game.see(700, FactorResult, &factors(end)), [CONFIRM], "{}", game.intent());
        assert_eq!(game.see(1_400, FactorConfirm, &accept_dialog()), [ACCEPT], "{}", game.intent());
        game
    };
    // A skill factor with three stars is common and does not count.
    let _plain = accept(2);
    let _blue = accept(3);
    let (mut stream, _) = listener.accept().unwrap();
    let mut request = [0; 2_048];
    let read = stream.read(&mut request).unwrap();
    assert!(String::from_utf8_lossy(&request[..read]).starts_with("POST /x"));
    stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n").unwrap();
    listener.set_nonblocking(true).unwrap();
    assert!(listener.accept().is_err());
}

#[test]
fn a_lost_final_confirmation_is_sent_again_only_on_its_own_dialog() {
    use SceneId::{FactorConfirm, FactorResult};
    let list = factors(roll(None, 3));
    let mut game = Game::new(78, AppConfig::default());
    assert_eq!(game.see(0, FactorResult, &list), [CONFIRM]);
    assert_eq!(game.see(300, FactorResult, &list), []);
    assert_eq!(game.see(700, FactorConfirm, &accept_dialog()), [ACCEPT]);
    let at = game.repeats(700, FactorConfirm, &accept_dialog(), ACCEPT);
    // The dialog closes at once. The list behind it shows its button until the server has answered.
    for ms in [800, 3_500, 6_000] {
        assert_eq!(game.see(at + ms, FactorResult, &list), [], "{ms}: {}", game.intent());
    }
    // One picture of another page in between does not offer the card again.
    game.see(at + 7_000, SceneId::SystemModal, &Default::default());
    assert_eq!(game.see(at + 7_500, FactorResult, &list), [], "{}", game.intent());
    // It never took this long. The choice was not taken and is made again.
    assert_eq!(game.see(at + 10_500, FactorResult, &list), [CONFIRM], "{}", game.intent());
}

#[test]
fn a_restart_frees_the_choice_it_interrupted() {
    use SceneId::{FactorConfirm, FactorResult, TitleStart};
    let list = factors(roll(None, 3));
    let mut game = Game::new(78, AppConfig::default());
    assert_eq!(game.see(0, FactorResult, &list), [CONFIRM]);
    assert_eq!(game.see(700, FactorConfirm, &accept_dialog()), [ACCEPT]);
    assert_eq!(game.see(2_000, FactorResult, &list), []);
    let at = (3..200).map(|s| s * 1_000).find(|&ms| {
        game.see(ms, FactorResult, &list);
        game.launches() == 1
    }).expect("no restart");
    game.see(at + 15_000, TitleStart, &Default::default());
    assert_eq!(game.see(at + 40_000, FactorResult, &list), [CONFIRM], "{}", game.intent());
    assert_eq!(game.see(at + 40_700, FactorConfirm, &accept_dialog()), [ACCEPT], "{}", game.intent());
}

#[test]
fn a_way_back_to_the_title_frees_the_choice_it_interrupted() {
    use SceneId::{ConnectionError, FactorConfirm, FactorResult, SystemModal, TitleStart};
    let list = factors(roll(None, 3));
    let button = ObservedControls { continue_button: Some((7, 8)), ..Default::default() };
    // The daily reset, or a lost connection that ends at the title by itself.
    for (scene, tag) in [(SystemModal, Some(0xF807)), (ConnectionError, None)] {
        let mut game = Game::new(78, AppConfig::default());
        assert_eq!(game.see(0, FactorResult, &list), [CONFIRM]);
        assert_eq!(game.see(700, FactorConfirm, &accept_dialog()), [ACCEPT]);
        assert_eq!(game.show(2_000, scene, tag, true, &button), [(7, 8)], "{}", game.intent());
        // Only the title proves that the request is over.
        assert_eq!(game.see(4_000, FactorResult, &list), [], "{}", game.intent());
        game.see(12_000, TitleStart, &Default::default());
        assert_eq!(game.see(40_000, FactorResult, &list), [CONFIRM], "{}", game.intent());
        assert_eq!(game.see(40_700, FactorConfirm, &accept_dialog()), [ACCEPT], "{}", game.intent());
        assert_eq!(game.launches(), 0);
    }
}

#[test]
fn a_lost_free_alarm_is_settled_as_not_taken_and_used_once() {
    use SceneId::{AlarmPrompt, RaceEntry};
    let mut cfg = AppConfig::default();
    cfg.parity.alarm_date_policy.enabled = true;
    cfg.races.max_alarms_per_run = 0;
    let prompt = ObservedControls {
        alarm_button: Some(ACCEPT), continue_button: Some(CANCEL),
        alarm: AlarmControls { free_daily_available: true, used_in_run: Some(0), ..Default::default() },
        ..Default::default()
    };
    let mut game = Game::new(24, cfg.clone());
    assert_eq!(game.see(0, AlarmPrompt, &prompt), [ACCEPT], "{}", game.intent());
    game.still(500..20_500, AlarmPrompt, &prompt);
    let lost = Some("free-alarm-24-not-applied".to_owned());
    assert_eq!(game.see(20_500, AlarmPrompt, &prompt), [ACCEPT], "{}", game.intent());
    assert_eq!(game.receipts(), [lost.clone(), None]);
    // Another count is another picture, so the wait starts again.
    let (mut counted, mut other) = (Game::new(24, cfg), prompt.clone());
    other.alarm.used_in_run = Some(1);
    assert_eq!(counted.see(0, AlarmPrompt, &prompt), [ACCEPT]);
    counted.still(500..10_000, AlarmPrompt, &prompt);
    counted.still(10_000..30_000, AlarmPrompt, &other);
    // The dialog is still closing, then the race is offered again.
    assert_eq!(game.see(20_900, AlarmPrompt, &prompt), []);
    game.see(24_000, RaceEntry, &paddock(RunningStyle::Front));
    assert_eq!(game.receipts(), [lost, Some("free-alarm-24-replayed".into())]);
}

const CHANGE: Point = (450, 560);
const PICK: Point = (200, 500);
const RESULTS: Point = (120, 880);

fn paddock(current_style: RunningStyle) -> ObservedControls {
    ObservedControls {
        paddock: Some(ObservedPaddock::PaddockView { current_style, front_runners: None, change_button: CHANGE }),
        paddock_navigation: Some(crate::vision_race::PaddockNavigation::ViewResults(RESULTS)),
        ..Default::default()
    }
}

fn picker(selected: RunningStyle) -> ObservedControls {
    let others = [(RunningStyle::End, (80, 500)), (RunningStyle::Pace, (320, 500)), (RunningStyle::Front, (440, 500))];
    ObservedControls {
        paddock: Some(ObservedPaddock::StyleModal {
            style_buttons: others.into_iter().chain([(RunningStyle::Late, PICK)]).collect(),
            selected_style: Some(selected), confirm_button: ACCEPT,
        }),
        ..Default::default()
    }
}

#[test]
fn every_lost_tap_of_a_style_change_is_sent_again() {
    use RunningStyle::{Front, Late};
    use SceneId::RaceEntry;
    let mut cfg = AppConfig::default();
    cfg.races.preferred_style = Late;
    let mut game = Game::new(25, cfg.clone());
    assert_eq!(game.see(0, RaceEntry, &paddock(Front)), [CHANGE], "{}", game.intent());
    let at = game.repeats(0, RaceEntry, &paddock(Front), CHANGE);
    assert_eq!(game.see(at + 600, RaceEntry, &picker(Front)), [PICK]);
    let at = game.repeats(at + 600, RaceEntry, &picker(Front), PICK);
    assert_eq!(game.see(at + 400, RaceEntry, &picker(Late)), [ACCEPT]);
    let at = game.repeats(at + 400, RaceEntry, &picker(Late), ACCEPT);
    // The picker is still closing, then the paddock shows the new style.
    assert_eq!(game.see(at + 300, RaceEntry, &picker(Late)), []);
    assert_eq!(game.see(at + 800, RaceEntry, &paddock(Late)), [RESULTS], "{}", game.intent());

    // The picker closed without taking the choice, and the first try to reopen it is lost.
    let mut game = Game::new(25, cfg);
    game.see(0, RaceEntry, &paddock(Front));
    game.see(600, RaceEntry, &picker(Front));
    assert_eq!(game.see(900, RaceEntry, &paddock(Front)), []);
    let at = 4_000;
    assert_eq!(game.see(at, RaceEntry, &paddock(Front)), [CHANGE], "{}", game.intent());
    game.see(at + 600, RaceEntry, &picker(Late));
    assert_eq!(game.see(at + 1_200, RaceEntry, &paddock(Front)), [CHANGE]);
    game.repeats(at + 1_200, RaceEntry, &paddock(Front), CHANGE);
}

#[test]
fn a_lost_close_of_the_trainee_status_is_sent_again() {
    use crate::vision_skill_shop::{ShopContext, opt_tests::*};
    let mut game = Game::new(78, AppConfig { skill_prefs: opt_prefs(), ..Default::default() });
    game.svc.attach_skill_models(ShopContext::breeding_fixture().breeder_priors);
    game.svc.runtime.lock().unwrap().catalog = Some(Arc::new(opt_catalog()));
    let mut shop = bar_shop(500, vec![card("王牌较量", Some(360), uma_vision::SkillPlusState::Available)],
        uma_vision::ObservedScrollbar { at_top: true, at_bottom: true, ..Default::default() }, None);
    shop.status_tap = Some(CHANGE);
    // The list fills the pictures of this test.
    shop.list_rect_px = Some(uma_core::StageRect { x: 0, y: 0, width: 720, height: 1280 });
    let shop = ObservedControls { skill_shop: Some(shop), skill_cart_empty: true, ..Default::default() };
    let status = ObservedControls {
        trainee_status: Some(TraineeStatus {
            grades: uma_core::ObservedFullAptitudes {
                surface: [Some(6), Some(0)], distance: [Some(6); 4], strategy: [Some(6); 4],
            },
            five_status: [None; 5], mood: None, close_button: Some(CANCEL),
        }),
        ..Default::default()
    };
    let page = Some(0xF6B0);
    assert_eq!(game.see(0, SceneId::SkillPurchase, &shop), [CHANGE], "{}", game.intent());
    assert_eq!(game.show(700, SceneId::SystemModal, page, true, &status), [CANCEL], "{}", game.intent());
    // Answered pages close within 1 s.
    for ms in [900, 1_700, 2_600] {
        assert_eq!(game.show(ms, SceneId::SystemModal, page, true, &status), []);
    }
    assert_eq!(game.show(2_900, SceneId::SystemModal, page, true, &status), [CANCEL], "{}", game.intent());
    assert_eq!(game.show(3_100, SceneId::SystemModal, page, true, &status), []);
    assert_eq!(game.see(3_900, SceneId::SkillPurchase, &shop), [(80, 90)], "{}", game.intent());
}

#[test]
fn missing_training_data_keeps_reading_and_a_frozen_page_restarts_the_game() {
    frozen_training(115_000, "no_progress");
}

#[test]
fn the_first_lobby_after_a_watchdog_restart_can_resume_training() {
    frozen_training(67_000, "watchdog_stall");
}

fn frozen_training(stall_ms: u64, reason: &str) {
    use SceneId::{CultivationLobby as Lobby, Training};
    let mut game = Game::new(57, AppConfig::default());
    {
        let mut rt = game.svc.runtime.lock().unwrap();
        rt.recovery.use_injected_time();
        rt.ops.use_injected_time();
        rt.router.note_sweep_progress(0);
    }
    let lobby = ObservedControls {
        training_entry: Some(NEXT), illness: Some(false),
        hud_turn: Some(uma_vision::VisionTurnObservation { vital_pct: Some(80.), ..Default::default() }),
        ..Default::default()
    };
    let unread = ObservedControls {
        restriction: Some(uma_brain::TrainingRestriction::Unrestricted),
        dismiss_notice: Some(PREV), ..Default::default()
    };
    assert_eq!(game.see(0, Lobby, &lobby), [NEXT], "{}", game.intent());
    {
        let mut rt = game.svc.runtime.lock().unwrap();
        let tracker = &mut rt.vision_tracker;
        let board = tracker.bundle.as_mut().unwrap();
        board.conditions = Some(crate::vision_uaf_conditions::UafConditions {
            failure_bias: 0, charming: false, positive: false,
        });
        // Four of the five pages were already counted. The last one never lands.
        board.swept_mask = 0b1_1110;
        tracker.uaf.history.last_turn_not_train = Some(true);
    }
    assert!(game.see(500, Training, &unread).is_empty());
    assert!(game.see(5_600, Training, &unread).is_empty());
    assert!(game.intent().contains("read what is missing"), "{}", game.intent());
    assert_eq!(game.see(6_000, Training, &unread), [PREV]);
    assert_eq!(game.see(6_500, Lobby, &lobby), [NEXT]);
    for ms in [7_000, 12_100, 13_100, 14_100, 15_100, 16_100, 18_000, 24_000] {
        assert!(game.see(ms, Training, &unread).is_empty());
        assert_eq!(game.launches(), 0, "{}", game.intent());
        assert_eq!(game.svc.snapshot().run_status, SessionRunStatus::Running);
    }
    // An actual stall is still owned by the watchdog.
    assert!(game.see(stall_ms, Training, &unread).is_empty());
    assert_eq!(game.launches(), 1, "{}", game.intent());
    assert_eq!(game.svc.snapshot().run_status, SessionRunStatus::Running);
    assert_eq!(game.svc.export_diagnostics()["career"]["last_restart"]["reason_code"], reason);
    {
        let rt = game.svc.runtime.lock().unwrap();
        let tracker = &rt.vision_tracker;
        let board = tracker.bundle.as_ref().unwrap();
        assert_eq!((board.turn, board.swept_mask, board.lobby_vital_pct), (57, 0, None));
        assert_eq!(tracker.uaf.history.last_turn_not_train, Some(true));
        assert!(!tracker.uaf.reading.reread);
    }
    assert_eq!(game.see(stall_ms + 10_000, Lobby, &lobby), [NEXT], "{}", game.intent());
    assert_eq!(game.launches(), 1);
    assert!(game.receipts().is_empty());
}

mod event;
mod reroll;
mod rest;
mod swap;
