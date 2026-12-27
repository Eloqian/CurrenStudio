//! The game's own automatic career, page by page through the engine's own step. Home with its bubble,
//! the dialog with the time, both tabs of the start page and the running page are recorded. Both
//! questions and everything after the end carry client texts in assumed places.
use super::{recovery::RecoveryDevice, *};
use crate::scenarios::{WAIT_NATURAL_TP_REASON, WAIT_OFFICIAL_AUTO_REASON};
use crate::vision_prep::tests::{b, mk};
use crate::{DefaultFrameObserver, ObservedControls, SessionRunStatus::Running};
use uma_core::OfficialPolicy;

const W: u32 = 720;
const H: u32 = 1280;
const SECOND: u64 = 1_000;
const MINUTE: u64 = 60 * SECOND;
type Place = [f64; 4];
type Point = (i32, i32);
/// Coloured places and texts.
type Drawn = (Vec<(Place, [u8; 4])>, Vec<(&'static str, Place)>);

const CAREER: Point = (475, 1094);
const MANUAL: Point = (191, 216);
const AUTOMATIC: Point = (532, 216);
const START: Point = (518, 1181);
const LEFT: Point = (202, 836);
const RIGHT: Point = (518, 836);

#[derive(Clone, Copy, Debug)]
enum Page {
    /// Text of the bubble over 养成.
    Home(&'static str),
    Manual,
    /// Which circle is green.
    Automatic(Option<usize>),
    /// The calendar behind 编辑.
    Calendar,
    /// The first of two neighbouring plans in view.
    Plans(u8),
    PlanLoaded,
    PlanQuestion(&'static str),
    PlanOverwrite(&'static str),
    /// Title or question over 取消 and one green button.
    Ask(&'static str, &'static str),
    /// The recorded dialog with this time.
    Dialog(&'static str),
    Playing(&'static str),
    /// The start page with this text on the left tab.
    Unread(&'static str),
    Refused,
    Offline,
    /// Texts that nobody knows.
    Strange(&'static str),
}

struct Game { svc: EngineService, device: Arc<RecoveryDevice>, dir: std::path::PathBuf, now: u64, id: u64, double: Option<bool>, coins: bool }

fn config() -> AppConfig {
    let mut cfg = AppConfig::default();
    cfg.parity.official_auto = true;
    cfg.policy.max_runs = 5;
    cfg
}

impl Game {
    fn new(cfg: AppConfig) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!("uma-official-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        let svc = EngineService::new(cfg);
        svc.set_config_path(dir.join("config.json"));
        let device = Arc::new(RecoveryDevice::default());
        svc.attach_device(device.clone(), &dir.join("ledger.jsonl")).unwrap();
        let game = Self { svc, device, dir, now: 1_800_000_000_000, id: 0, double: None, coins: false };
        game.observe_pages();
        game.svc.set_input_lease(InputLease::Auto);
        game.svc.try_set_run_status(Running).unwrap();
        let mut rt = game.svc.runtime.lock().unwrap();
        rt.recovery.bind_app("org.example.game", 0);
        rt.recovery.use_injected_time();
        rt.ops.use_injected_time();
        drop(rt);
        game
    }

    fn observe_pages(&self) {
        let refs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
        self.svc.set_frame_observer(Some(DefaultFrameObserver::load_layouts_from_dir(&refs).unwrap().attach(&self.svc)));
    }

    fn see(&mut self, after_ms: u64, page: Page) -> Option<Point> {
        const GREEN: [u8; 4] = [120, 201, 11, 255];
        const WHITE: [u8; 4] = [250, 250, 250, 255];
        const INK: [u8; 4] = [30, 30, 30, 255];
        self.id += 1;
        let dialog = |title: &'static str, no: &'static str, yes: &'static str| -> Drawn {
            (vec![
                ([0.012, 0.345, 0.988, 0.705], WHITE), ([0.525, 0.625, 0.91, 0.68], GREEN),
            ], vec![
                (title, [0.30, 0.3102, 0.70, 0.3383]), (no, [0.2236, 0.6383, 0.3389, 0.6687]), (yes, [0.6389, 0.6398, 0.8028, 0.6672]),
            ])
        };
        let start = |automatic: bool| {
            let (left, right) = if automatic { (WHITE, GREEN) } else { (GREEN, WHITE) };
            (vec![
                ([0.024, 0.1539, 0.4986, 0.1844], left), ([0.4986, 0.1539, 0.976, 0.1844], right),
                ([0.52, 0.892, 0.92, 0.954], GREEN), ([0.62, 0.915, 0.79, 0.930], INK),
            ], vec![
                ("最终确认", [0.4111, 0.0375, 0.5903, 0.0672]), ("普通养成", [0.1972, 0.1562, 0.3347, 0.1812]),
                ("自主训练养成", [0.6375, 0.1578, 0.8417, 0.1805]), ("消耗15训练值开始养成。是否确认执行？", [0.2278, 0.8195, 0.7611, 0.8406]),
                ("训练值", [0.3319, 0.8555, 0.4292, 0.8758]), ("40", [0.4847, 0.8570, 0.5278, 0.8742]), ("25", [0.6250, 0.8570, 0.6653, 0.8742]),
                ("取消", [0.2250, 0.9109, 0.3361, 0.9391]),
                if automatic { ("自主训练养成开始！", [0.5500, 0.9117, 0.8903, 0.9383]) } else { ("开始养成！", [0.6167, 0.9109, 0.7986, 0.9383]) },
            ])
        };
        let (mut rects, mut texts) = match page {
            Page::Home(bubble) => (vec![([0.44, 0.825, 0.88, 0.885], [200, 200, 200, 255]), ([0.60, 0.84, 0.80, 0.87], INK)], vec![
                (bubble, [0.6778, 0.7586, 0.8458, 0.782]), ("养成", [0.7625, 0.8352, 0.9361, 0.8812]),
                ("强化编成", [0.0403, 0.9656, 0.1708, 0.9875]), ("剧情", [0.2361, 0.9656, 0.3069, 0.9883]),
                ("主页", [0.4625, 0.9672, 0.5375, 0.9883]), ("招募", [0.8569, 0.9656, 0.9319, 0.9883]),
            ]),
            Page::Manual => start(false),
            Page::Unread(left) => {
                let (rects, mut texts) = start(false);
                texts[1].0 = left; (rects, texts)
            }
            Page::Automatic(chosen) => {
                let (mut rects, mut texts) = start(true);
                texts.push(("自主训练方针", [0.045, 0.36, 0.22, 0.38]));
                rects.push(([0.80, 0.462, 0.95, 0.498], WHITE));
                texts.extend([("参赛计划", [0.045, 0.47, 0.17, 0.49]), ("编辑", [0.835, 0.47, 0.905, 0.49])]);
                for (n, second) in ["平衡", "耐力", "短途赛"].into_iter().enumerate() {
                    let left = 0.17 + 0.30 * n as f64;
                    rects.push(([left - 0.09, 0.405, left - 0.03, 0.435], if chosen == Some(n) { GREEN } else { [222, 222, 226, 255] }));
                    texts.push(("重视", [left, 0.397, left + 0.06, 0.417]));
                    texts.push((second, [left, 0.421, left + 0.09, 0.441]));
                }
                (rects, texts)
            }
            Page::Calendar | Page::Plans(_) | Page::PlanLoaded | Page::PlanQuestion(_) | Page::PlanOverwrite(_) => start_page::plan_page(page),
            Page::Ask(title, yes) => dialog(title, "取消", yes),
            Page::Dialog(time) => {
                let (rects, mut texts) = dialog("自主训练养成", "取消", "前往养成");
                texts.extend([("删除数据", [0.8, 0.3719, 0.9208, 0.3937]), (time, [0.6583, 0.5445, 0.8708, 0.5656]),
                    ("剩余时间", [0.4625, 0.5547, 0.5722, 0.5742])]);
                (rects, texts)
            }
            Page::Playing(time) => (vec![], vec![("剩余时间", [0.20, 0.86, 0.32, 0.88]), (time, [0.45, 0.86, 0.65, 0.88])]),
            Page::Refused => {
                let (rects, mut texts) = dialog("确认", "否", "回复");
                texts.extend([("还需2训练值才可开始养成", [0.30, 0.47, 0.70, 0.49]), ("是否回复训练值？", [0.36, 0.52, 0.63, 0.54])]);
                (rects, texts)
            }
            Page::Offline => {
                let (rects, mut texts) = dialog("网络错误", "取消", "重试");
                texts.push(("请检查网络", [0.25, 0.4766, 0.75, 0.4992]));
                (rects, texts)
            }
            Page::Strange(text) => (vec![], vec![(text, [0.30, 0.40, 0.70, 0.43])]),
        };
        if let Some(on) = self.double.filter(|_| matches!(page, Page::Manual | Page::Automatic(_))) {
            rects.push(([0.108, 0.736, 0.153, 0.762], if on { GREEN } else { WHITE }));
            texts.push(("活动加速（消耗2倍训练值）", [0.1722, 0.7398, 0.5319, 0.7586]));
        }
        if self.coins { start_page::coins_due(&mut texts); }
        texts.retain(|(text, _)| !text.is_empty());
        // Everything moves a little, as home and the running page do.
        let shade = 40 + (self.id % 120) as u8;
        rects.push(([0.0, 0.0, 0.03, 0.03], [shade, shade, shade, 255]));
        let boxes = texts.iter().map(|(text, at)| b(text, *at, W, H)).collect();
        let hint = if matches!(page, Page::Home(_)) { SceneId::Home } else { SceneId::Unknown };
        self.show(after_ms, mk(W, H, &rects), boxes, (hint, None))
    }

    fn show(&mut self, after_ms: u64, mut frame: Frame, boxes: Vec<uma_vision::OcrTextBox>, hint: (SceneId, Option<u16>)) -> Option<Point> {
        self.now += after_ms;
        (frame.frame_id, frame.captured_at_ms) = (self.id, self.now);
        self.svc.runtime.lock().unwrap().cached_ocr_frame = Some((frame.clone(), Arc::new(boxes)));
        let before = self.device.taps.load(Ordering::Relaxed);
        let mapper = ViewportMapper::from_size(W, H).unwrap();
        self.svc.runtime_bridge().step_observation_with_hint(&frame, &mapper, true, None, self.now, Some(hint));
        let sent = self.device.taps.load(Ordering::Relaxed) - before;
        match self.svc.snapshot().latest_flow_intent {
            Some(ActionIntent::Tap { x, y, .. }) if sent == 1 => Some((x, y)),
            other => { assert_eq!(sent, 0, "{other:?}"); None }
        }
    }

    /// A career page with the controls that its own recogniser would give.
    fn career(&mut self, scene: SceneId, tag: Option<u16>, controls: ObservedControls) -> Option<Point> {
        self.svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| controls.clone())));
        self.id += 1;
        let tap = self.show(2 * SECOND, mk(W, H, &[]), Vec::new(), (scene, tag));
        self.observe_pages();
        tap
    }

    #[track_caller]
    fn taps(&mut self, after_ms: u64, page: Page, at: Point) {
        let tap = self.see(after_ms, page);
        assert!(tap.is_some_and(|p| p.0.abs_diff(at.0) <= 4 && p.1.abs_diff(at.1) <= 4),
            "{page:?}: {tap:?} {:?} {:?}", self.svc.snapshot().latest_flow_intent, self.status());
    }

    /// The declared wait: no input, no stall, no restart.
    #[track_caller]
    fn holds(&mut self, after_ms: u64, page: Page) {
        let launches = self.launches();
        assert_eq!(self.see(after_ms, page), None);
        let state = self.svc.snapshot();
        assert!(matches!(&state.latest_flow_intent, Some(ActionIntent::Wait { reason, .. }) if reason == WAIT_OFFICIAL_AUTO_REASON),
            "{page:?}: {:?}", state.latest_flow_intent);
        assert_eq!((state.watchdog_stall.unwrap().level, state.run_status, self.launches()), (StallLevel::Healthy, Running, launches));
    }

    #[track_caller]
    fn holds_for(&mut self, minutes: u64, page: Page) {
        for _ in 0..minutes * 2 { self.holds(30 * SECOND, page); }
    }

    fn launches(&self) -> usize { self.device.launches.load(Ordering::Relaxed) }
    fn status(&self) -> SessionRunStatus { self.svc.snapshot().run_status }

    fn start(&mut self) {
        self.taps(SECOND, Page::Manual, AUTOMATIC);
        self.taps(SECOND, Page::Automatic(Some(0)), START);
    }

    /// From the bubble to the wait with a known end.
    fn read_time(&mut self, time: &'static str) {
        self.taps(5 * SECOND, RUNNING, CAREER);
        self.taps(SECOND, Page::Dialog(time), LEFT);
        self.holds(SECOND, RUNNING);
    }
}

impl Drop for Game {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); }
}

#[path = "official_auto_start_tests.rs"] mod start_page;
#[path = "official_auto_by_hand_tests.rs"] mod by_hand;
#[path = "official_auto_notice_tests.rs"] mod notices;

const RUNNING: Page = Page::Home("自主训练中");
const QUESTION: Page = Page::Ask("自主训练养成开始确认", "确定");
const RACE_PLAN: Page = Page::PlanQuestion("我的参赛计划2");

#[test]
fn a_whole_career_from_the_start_page_to_the_next_start() {
    let mut cfg = config();
    cfg.parity.official.policy = OfficialPolicy::Stamina;
    let mut game = Game::new(cfg);
    game.taps(0, Page::Manual, AUTOMATIC);
    // The old picture stays for a moment.
    assert_eq!(game.see(300, Page::Manual), None);
    game.taps(SECOND, Page::Automatic(Some(0)), (295, 536));
    game.taps(SECOND, Page::Automatic(Some(1)), START);
    game.taps(SECOND, QUESTION, RIGHT);
    game.taps(2 * SECOND, RACE_PLAN, RIGHT);
    assert_eq!(game.see(SECOND, Page::Strange("自主训练养成开始！")), None);
    game.holds(5 * SECOND, Page::Playing("剩余 0:49:50"));
    // That page gave the time, so home needs no dialog.
    game.holds_for(51, RUNNING);
    game.taps(MINUTE, RUNNING, CAREER);
    game.taps(SECOND, Page::Ask("自主训练养成完成", "前往养成"), RIGHT);
    game.taps(2 * SECOND, Page::Ask("自主训练养成结果", "确定"), RIGHT);

    // From here on it is the ordinary code: skills, factors, home, count.
    let hub = ObservedControls { continue_button: Some((8, 3)), skill_open: Some((5, 5)), ..Default::default() };
    assert_eq!(game.career(SceneId::SkillPurchase, None, hub), Some((5, 5)));
    let run = game.svc.snapshot().game.unwrap().identity.run_id;
    let factors = ObservedControls {
        factor_screen: Some(uma_vision::ObservedFactorScreen {
            viewport: uma_vision::factor_scan::FactorViewport { at_top: Some(true), at_bottom: Some(true), ..Default::default() },
            blue_stat: Some(1), blue_stars: 2, red_tag: Some("mile".into()), red_stars: 2, green_stars: 2,
            confirm_tap: Some((7, 7)), ..Default::default()
        }),
        ..Default::default()
    };
    assert_eq!(game.career(SceneId::FactorResult, None, factors), Some((7, 7)));
    let result = ObservedControls { continue_button: Some((21, 21)), ..Default::default() };
    assert_eq!(game.career(SceneId::RaceResult, Some(0xF001), result), Some((21, 21)));
    let counted = |game: &Game| game.svc.diagnostic_events().0.iter().filter(|e| e.action_summary == "run_summary").count();
    assert_eq!(counted(&game), 0);
    game.see(5 * SECOND, Page::Home("因子确定前"));
    assert_eq!((counted(&game), game.status()), (1, Running));
    game.taps(5 * SECOND, Page::Manual, AUTOMATIC);
    assert_ne!(game.svc.snapshot().game.unwrap().identity.run_id, run);
    game.taps(SECOND, Page::Automatic(Some(1)), START);
    game.taps(SECOND, QUESTION, RIGHT);
}

#[test]
fn an_hour_on_home_is_no_stall() {
    let mut game = Game::new(config());
    let mut ops = AppConfig::default().ops;
    ops.sleep_after_minutes = Some(10);
    game.svc.runtime.lock().unwrap().ops = crate::OpsPolicyState::new(&ops, game.now);
    game.svc.runtime.lock().unwrap().ops.use_injected_time();
    game.read_time("①还有1:00:00");
    game.holds_for(61, RUNNING);
    // A bubble that is not read says nothing. The line can go away in between.
    game.holds(SECOND, Page::Home(""));
    game.taps(SECOND, Page::Offline, RIGHT);
    game.holds(5 * SECOND, RUNNING);
    // The time is over, so the dialog is looked at again.
    game.taps(MINUTE, RUNNING, CAREER);
    assert_eq!(game.launches(), 0);
}

#[test]
fn a_restarted_program_goes_on_from_the_bubble_and_starts_nothing() {
    let mut game = Game::new(config());
    game.read_time("①还有0:35:58");
    game.holds_for(37, RUNNING);
    game.taps(MINUTE, RUNNING, CAREER);
    // The recorded dialog without time left leads to the finished career.
    game.taps(SECOND, Page::Dialog("还有0:00:00"), RIGHT);
}

#[test]
fn a_frozen_game_is_restarted_during_the_wait_and_the_wait_goes_on() {
    let mut game = Game::new(config());
    game.start();
    game.taps(SECOND, QUESTION, RIGHT);
    game.read_time("还有0:49:00");
    // The same pixels again and again.
    let still = mk(W, H, &[]);
    for _ in 0..4 {
        game.id += 1;
        game.show(31 * SECOND, still.clone(), Vec::new(), (SceneId::Home, None));
    }
    assert_eq!((game.launches(), game.status()), (1, Running));
    game.see(20 * SECOND, Page::Strange("LOADING"));
    game.holds(20 * SECOND, RUNNING);
    game.holds_for(45, RUNNING);
    game.taps(5 * MINUTE, RUNNING, CAREER);
}

#[test]
fn a_shortage_of_tp_is_waited_out_on_the_start_page_and_the_tab_stays() {
    let mut game = Game::new(config());
    game.start();
    game.taps(SECOND, Page::Refused, LEFT);
    for _ in 0..39 {
        assert_eq!(game.see(30 * SECOND, Page::Automatic(Some(0))), None);
        let state = game.svc.snapshot();
        assert!(matches!(&state.latest_flow_intent, Some(ActionIntent::Wait { reason, .. }) if reason == WAIT_NATURAL_TP_REASON));
        assert_eq!((state.watchdog_stall.unwrap().level, state.run_status), (StallLevel::Healthy, Running));
    }
    game.taps(31 * SECOND, Page::Automatic(Some(0)), START);
    game.taps(SECOND, QUESTION, RIGHT);
    assert_eq!(game.launches(), 0);

    let mut cfg = config();
    cfg.prep.tp_recovery = uma_core::TpRecoveryPolicy::DrinkOnly;
    let mut game = Game::new(cfg);
    game.start();
    game.taps(SECOND, Page::Refused, RIGHT);
}

/// Every look sets the next one, so a misread time costs one look more and nothing else.
#[test]
fn a_career_that_is_not_over_yet_is_looked_at_again_at_its_new_time() {
    let mut game = Game::new(config());
    game.read_time("还有0:01:00");
    game.holds_for(2, RUNNING);
    for _ in 0..3 {
        game.taps(MINUTE, RUNNING, CAREER);
        game.taps(SECOND, Page::Dialog("还有0:30:00"), LEFT);
        game.holds_for(31, RUNNING);
    }
    assert_eq!((game.status(), game.launches()), (Running, 0));
}

#[test]
fn a_running_page_that_stays_past_its_time_is_restarted_like_any_other_page() {
    let mut game = Game::new(config());
    game.start();
    game.holds(5 * SECOND, Page::Playing("剩余 0:01:00"));
    game.holds_for(2, Page::Playing("剩余 0:00:30"));
    for _ in 0..12 { assert_eq!(game.see(10 * SECOND, Page::Playing("剩余 0:00:01")), None); }
    assert_eq!((game.status(), game.launches()), (Running, 1));
    // Home then tells what is true.
    game.taps(10 * SECOND, RUNNING, CAREER);
    game.taps(SECOND, Page::Dialog("还有0:00:00"), RIGHT);
}

#[test]
fn an_unreadable_time_counts_fifty_minutes_from_the_start() {
    let mut game = Game::new(config());
    game.start();
    game.taps(10 * SECOND, QUESTION, RIGHT);
    game.taps(MINUTE, RUNNING, CAREER);
    for _ in 0..2 { assert_eq!(game.see(SECOND, Page::Dialog("还有")), None); }
    game.taps(SECOND, Page::Dialog("还有"), LEFT);
    game.holds_for(48, RUNNING);
    // Past that time an unread clock is no reason to look every few seconds.
    game.taps(MINUTE, RUNNING, CAREER);
    for _ in 0..2 { assert_eq!(game.see(SECOND, Page::Dialog("还有")), None); }
    game.taps(SECOND, Page::Dialog("还有"), LEFT);
    game.holds_for(1, RUNNING);
    game.taps(MINUTE + SECOND, RUNNING, CAREER);
}

#[test]
fn the_tab_follows_the_setting_and_a_foreign_question_is_declined() {
    let mut game = Game::new(AppConfig::default());
    game.taps(0, Page::Automatic(Some(0)), MANUAL);
    game.taps(SECOND, Page::Manual, START);

    let mut game = Game::new(AppConfig::default());
    game.taps(0, QUESTION, LEFT);

    let mut cfg = config();
    cfg.parity.official.load_race_plan = false;
    let mut game = Game::new(cfg);
    // Nobody checked the page behind this question.
    game.taps(0, QUESTION, LEFT);
    game.start();
    game.taps(2 * SECOND, RACE_PLAN, LEFT);
    game.taps(2 * SECOND, QUESTION, RIGHT);
}

#[test]
fn nothing_starts_while_the_tabs_are_not_read() {
    // Its start button would begin whatever the page shows, for the full price.
    let mut game = Game::new(config());
    for left in ["", "普通"] { assert_eq!(game.see(SECOND, Page::Unread(left)), None, "{left}"); }
    game.taps(SECOND, Page::Manual, AUTOMATIC);
    for _ in 0..12 { assert_eq!(game.see(10 * SECOND, Page::Unread("")), None); }
    assert_eq!((game.status(), game.launches()), (Running, 1));
    // Without the setting the page needs no tab.
    Game::new(AppConfig::default()).taps(0, Page::Unread(""), START);
}

#[test]
fn the_finished_bubble_ends_the_wait_before_its_time() {
    let mut game = Game::new(config());
    game.read_time("还有0:49:00");
    game.taps(MINUTE, Page::Home("自主训练养成完成"), CAREER);
    for _ in 0..12 { assert_eq!(game.see(10 * SECOND, Page::Strange("第一页")), None); }
    assert_eq!((game.status(), game.launches()), (Running, 1));
}

#[test]
fn an_animation_of_the_running_career_is_not_skipped() {
    let mut game = Game::new(config());
    game.start();
    let skip = || ObservedControls { continue_button: Some((650, 1200)), ..Default::default() };
    assert_eq!(game.career(SceneId::CareerPlayback, Some(0xF502), skip()), None);
    game.read_time("还有0:49:00");
    assert_eq!(game.career(SceneId::CareerPlayback, Some(0xF502), skip()), None);
    game.holds(SECOND, RUNNING);
}

#[test]
fn an_unknown_page_gets_the_one_restart_and_the_bubble_tells_the_rest() {
    for late in [false, true] {
        let mut game = Game::new(config());
        if late {
            game.read_time("还有0:01:00");
            game.taps(4 * MINUTE, RUNNING, CAREER);
        } else {
            game.start();
        }
        for _ in 0..12 { assert_eq!(game.see(10 * SECOND, Page::Strange("第一页")), None); }
        assert_eq!((game.status(), game.launches()), (Running, 1));
        assert_eq!(game.career(SceneId::TitleStart, None, ObservedControls::default()), None);
        // The career ran on at the server. Nothing is started a second time.
        game.taps(10 * SECOND, RUNNING, CAREER);
        game.taps(SECOND, Page::Dialog("还有0:20:00"), LEFT);
        game.holds(SECOND, RUNNING);
    }
    // Nothing but that page comes any more. The general watchdog ends it, and no tap was sent.
    let mut game = Game::new(config());
    game.start();
    for _ in 0..40 { assert_eq!(game.see(10 * SECOND, Page::Strange("第一页")), None); }
    assert!(matches!(game.status(), SessionRunStatus::Paused { .. }));
    assert_eq!(game.launches(), 2, "once from the start page and once from no known page");
}
