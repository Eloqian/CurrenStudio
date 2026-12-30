//! Trouble outside the turns, replayed picture by picture through the engine's own step.
use super::{recovery::RecoveryDevice, *};
use crate::{DefaultFrameObserver, SessionRunStatus::Running};
use uma_core::{PixelFormat, StageRect};
use uma_vision::OcrTextBox;

const W: usize = 180;
const H: usize = 320;
type Place = [f64; 4];

struct Page { paints: Vec<(Place, [u8; 3])>, text: Vec<(&'static str, Place)> }

const GREEN: [u8; 3] = [110, 200, 20];
const WHITE: [u8; 3] = [250, 250, 250];
const LEFT: Place = [0.08, 0.62, 0.48, 0.685];
const RIGHT: Place = [0.52, 0.62, 0.92, 0.685];
const MIDDLE: Place = [0.305, 0.62, 0.695, 0.685];

fn dialog(title: &'static str, body: &'static str) -> Page {
    Page { paints: vec![([0.012, 0.345, 0.988, 0.705], WHITE)], text: vec![
        (title, [0.40, 0.3094, 0.60, 0.3391]), (body, [0.25, 0.4766, 0.75, 0.4992]),
    ] }
}

impl Page {
    fn button(mut self, place: Place, color: [u8; 3], text: &'static str) -> Self {
        let [x0, _, x1, _] = place;
        self.paints.push((place, color));
        self.text.push((text, [(x0 + x1) / 2. - 0.06, 0.637, (x0 + x1) / 2. + 0.06, 0.669]));
        self
    }
}

/// The title is known from the older scripts, the place of the button too. Not recorded.
fn offline() -> Page { dialog("网络错误", "请检查网络").button(RIGHT, GREEN, "重试") }

fn connecting() -> Page { Page { paints: vec![], text: vec![("连接中", [0.75, 0.05, 0.90, 0.075])] } }

/// Nothing on it can be read.
fn blank() -> Page { Page { paints: vec![], text: vec![] } }

fn home() -> Page {
    Page { paints: vec![], text: vec![
        ("养成", [0.76, 0.835, 0.94, 0.881]), ("强化编成", [0.04, 0.965, 0.17, 0.988]),
        ("剧情", [0.23, 0.965, 0.31, 0.988]), ("主页", [0.46, 0.967, 0.54, 0.988]),
        ("赛事", [0.70, 0.970, 0.76, 0.987]), ("招募", [0.85, 0.966, 0.93, 0.987]),
    ] }
}

fn downloading(shown: &'static str) -> Page {
    Page { paints: vec![], text: vec![
        ("正在下载数据", [0.0444, 0.8430, 0.2486, 0.8664]), (shown, [0.8097, 0.8422, 0.9597, 0.8695]),
        ("网络状态不好的话，可能会花费一些时间。", [0.2514, 0.8914, 0.7514, 0.9156]),
    ] }
}

struct Session { svc: EngineService, device: Arc<RecoveryDevice>, dir: std::path::PathBuf, now: u64, id: u64 }

impl Session {
    fn new(auto_relaunch_game: bool) -> Self {
        let dir = std::env::temp_dir().join(format!("uma-trouble-{}-{:?}", std::process::id(), std::thread::current().id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = AppConfig::default();
        cfg.ops.auto_relaunch_game = auto_relaunch_game;
        let svc = EngineService::new(cfg);
        let device = Arc::new(RecoveryDevice::default());
        svc.attach_device(device.clone(), &dir.join("ledger.jsonl")).unwrap();
        let refs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
        assert!(svc.load_vision_references_from_dir(&refs).unwrap() > 0);
        let observer = DefaultFrameObserver::load_layouts_from_dir(&refs).unwrap().attach(&svc);
        svc.set_frame_observer(Some(observer));
        svc.set_input_lease(InputLease::Auto);
        svc.try_set_run_status(Running).unwrap();
        {
            let mut rt = svc.runtime.lock().unwrap();
            rt.recovery.bind_app("org.example.game", 0);
            rt.recovery.use_injected_time();
            rt.ops.use_injected_time();
        }
        Self { svc, device, dir, now: 0, id: 0 }
    }

    /// The next picture, this long after the last one. Returns the tap it led to.
    fn see(&mut self, after_ms: u64, page: &Page) -> Option<(i32, i32)> { self.see_as(after_ms, page, None) }

    fn see_as(&mut self, after_ms: u64, page: &Page, scene: Option<SceneId>) -> Option<(i32, i32)> {
        self.now += after_ms;
        self.id += 1;
        let mut bytes = [90, 90, 90, 255].repeat(W * H);
        let at = |v: f64, size: usize| (v * size as f64).round() as usize;
        for ([x0, y0, x1, y1], color) in &page.paints {
            for y in at(*y0, H)..at(*y1, H) {
                for x in at(*x0, W)..at(*x1, W) {
                    bytes[4 * (y * W + x)..][..3].copy_from_slice(color);
                }
            }
        }
        let frame = Frame {
            frame_id: self.id, captured_at_ms: self.now, width: W as u32, height: H as u32,
            format: PixelFormat::Rgba8, bytes: bytes.into(),
        };
        let boxes = page.text.iter().map(|(text, [x0, y0, x1, y1])| {
            let (x, y) = (at(*x0, W) as u32, at(*y0, H) as u32);
            OcrTextBox { text: (*text).into(), confidence: 0.99, rect_px: StageRect {
                x, y, width: at(*x1, W) as u32 - x, height: at(*y1, H) as u32 - y,
            } }
        }).collect();
        self.svc.runtime.lock().unwrap().cached_ocr_frame = Some((frame.clone(), Arc::new(boxes)));
        let before = self.taps();
        let mapper = ViewportMapper::from_size(W as u32, H as u32).unwrap();
        self.svc.runtime_bridge().step_observation_with_hint(&frame, &mapper, true, None, self.now, scene.map(|s| (s, None)));
        match self.svc.snapshot().latest_flow_intent {
            Some(ActionIntent::Tap { x, y, .. }) if self.taps() > before => Some((x, y)),
            _ => { assert_eq!(self.taps(), before); None }
        }
    }

    fn taps(&self) -> usize { self.device.taps.load(Ordering::Relaxed) }
    fn launches(&self) -> usize { self.device.launches.load(Ordering::Relaxed) }
    fn status(&self) -> SessionRunStatus { self.svc.snapshot().run_status }

    /// Every retry shows the page behind, then the spinner for 20 s, the page behind
    /// again and then the dialog. Returns the times of the retries.
    fn stay_offline(&mut self, until_ms: u64, behind: fn() -> Page) -> Vec<u64> {
        let mut retries = Vec::new();
        while self.now < until_ms && self.status() == Running {
            if self.see(2_500, &offline()).is_some() {
                retries.push(self.now);
                for (after_ms, page) in [(300, behind()), (300, connecting()), (20_000, connecting()), (300, behind())] {
                    assert_eq!(self.see(after_ms, &page), None, "the answer is still open");
                }
            }
        }
        retries
    }
}

impl Drop for Session {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); }
}

/// 24 December: the player drew cards elsewhere, came back and started the script again.
fn conflict() -> Page {
    dialog("连接冲突错误", "已在其他设备登录，即将返回标题界面").button(MIDDLE, WHITE, "返回标题页面")
}

#[test]
fn a_start_takes_the_login_back_once_and_never_again() {
    let mut game = Session::new(true);
    game.see(0, &home());
    let (x, y) = game.see(1_000, &conflict()).expect("the start asks for the account");
    assert!(x.abs_diff(90) <= 2 && y.abs_diff(209) <= 3, "{x} {y}");
    assert_eq!(game.see(300, &conflict()), None);
    game.svc.runtime.lock().unwrap().ops.note_online();
    assert_eq!(game.see(60_000, &conflict()), None);
    assert!(matches!(game.status(), SessionRunStatus::Paused { reason, .. } if reason == "AccountTakeoverPaused"));

    // A login elsewhere during the run is the player's.
    drop(game);
    let mut game = Session::new(true);
    game.svc.runtime.lock().unwrap().ops.note_online();
    game.see(0, &home());
    assert_eq!(game.see(1_000, &conflict()), None);
    assert!(matches!(game.status(), SessionRunStatus::Paused { .. }));
    assert_eq!(game.launches(), 0);
}

#[test]
fn a_line_that_is_down_for_minutes_is_retried_and_the_page_behind_goes_on() {
    // The spinners of all attempts together last longer than one load may.
    for behind in [blank as fn() -> Page, home] {
        let mut game = Session::new(true);
        game.see(0, &home());
        let retries = game.stay_offline(10 * 60_000, behind);
        assert!((10..=20).contains(&retries.len()), "{retries:?}");
        for (n, pair) in retries.windows(2).enumerate() {
            assert!(pair[1] - pair[0] >= (1_000 << n.min(6)).min(60_000), "{retries:?}");
        }
        // Back on the page from before, which did not stall in the meantime.
        for _ in 0..20 {
            game.see(1_000, &home());
            let intent = game.svc.snapshot().latest_flow_intent;
            assert!(!matches!(&intent, Some(ActionIntent::Wait { reason, .. }) if reason == "await freeze recovery"), "{intent:?}");
        }
        assert_eq!((game.launches(), game.status()), (0, Running));
        // A new outage starts with quick attempts again.
        game.see(60_000, &home());
        assert!(game.see(500, &offline()).is_some());
    }
}

#[test]
fn a_line_that_stays_down_gets_one_restart_and_then_a_person() {
    for (auto, launches) in [(true, 1), (false, 0)] {
        let mut game = Session::new(auto);
        game.see(0, &home());
        game.stay_offline(31 * 60_000, home);
        assert_eq!((game.launches(), game.status() == Running), (launches, auto));
        game.stay_offline(80 * 60_000, home);
        assert_eq!((game.launches(), game.status() == Running), (launches, false));
        // The restarted game gets the whole time once more.
        let minutes = game.now / 60_000;
        assert!(if auto { (60..70).contains(&minutes) } else { (30..32).contains(&minutes) }, "{minutes}");
    }
}

#[test]
fn a_lost_connection_is_retried_whatever_its_text_and_the_page_behind_say() {
    // None of these texts is recorded.
    for (body, behind) in [("请确认网络连接后重试", "剧情"), ("是否重试？", "剧情"), ("请检查网络", "重新获得因子"), ("请检查网络", "消耗30TP")] {
        let mut game = Session::new(true);
        game.see(0, &home());
        let mut page = dialog("网络错误", body).button(RIGHT, GREEN, "重试");
        page.text.push((behind, [0.30, 0.80, 0.70, 0.83]));
        let tap = game.see(2_000, &page);
        assert!(tap.is_some_and(|(x, y)| (120..140).contains(&x) && (200..215).contains(&y)), "{body} {behind} {tap:?}");
    }
}

#[test]
fn another_login_ends_the_retries_at_once() {
    let mut game = Session::new(true);
    game.see(0, &home());
    game.svc.runtime.lock().unwrap().ops.note_online();
    assert!(game.see(500, &offline()).is_some());
    let taps = game.taps();
    game.see(5_000, &dialog("连接冲突错误", "已在其他设备登录，即将返回标题界面").button(MIDDLE, WHITE, "返回标题页面"));
    assert_eq!(game.status(), SessionRunStatus::paused("AccountTakeoverPaused"));
    game.see(5_000, &offline());
    assert_eq!((game.taps(), game.launches()), (taps, 0));
}

#[test]
fn a_long_download_runs_while_its_counter_rises() {
    // Two seconds between the pictures, one step of the counter every minute.
    const SHOWN: [&str; 6] = ["7.21%", "7.22%", "31.5%", "80.41%", "99.99%", "100%"];
    let mut game = Session::new(true);
    game.see(0, &home());
    let taps = game.taps();
    for shown in SHOWN {
        for _ in 0..30 {
            assert_eq!(game.see(2_000, &downloading(shown)), None);
        }
        assert_eq!((game.launches(), game.status()), (0, Running), "{shown}");
    }
    // The counter stands still from here on.
    for _ in 0..20 {
        game.see(2_000, &downloading("100%"));
    }
    assert_eq!((game.launches(), game.taps()), (1, taps));
    assert_eq!(game.svc.export_diagnostics()["career"]["last_restart"]["event"], "relaunch_game");
}

#[test]
fn a_download_question_is_accepted_and_a_lost_tap_is_sent_again() {
    // The first wording is recorded, the second is not.
    for (title, body) in [("数据下载", "下载附加数据"), ("追加数据下载", "需要下载追加数据，是否下载？")] {
        let mut game = Session::new(true);
        game.see(0, &home());
        let question = dialog(title, body).button(LEFT, WHITE, "取消").button(RIGHT, GREEN, "确定");
        let tap = game.see(2_000, &question);
        assert!(tap.is_some_and(|(x, y)| (120..140).contains(&x) && (200..215).contains(&y)), "{title} {tap:?}");
        assert_eq!(game.see(300, &question), None, "{title}");
        assert_eq!(game.see(3_000, &question), tap, "{title}");
        assert_eq!(game.see(300, &downloading("0.01%")), None);
        assert_eq!((game.launches(), game.status()), (0, Running));
    }
}

#[test]
fn news_about_maintenance_is_closed_and_a_maintenance_without_a_way_on_stops_after_a_second_look() {
    let mut game = Session::new(true);
    game.see(0, &home());
    let news = Page {
        paints: vec![
            ([0.012, 0.025, 0.988, 0.073], GREEN), ([0.012, 0.073, 0.988, 0.976], WHITE), ([0.057, 0.845, 0.94, 0.865], GREEN),
        ],
        text: vec![
            ("公告", [0.4514, 0.0352, 0.5500, 0.0680]),
            ("我们将进行预计8小时的版本更新维护，", [0.0792, 0.2539, 0.8778, 0.2750]),
            ("【维护内容】", [0.0806, 0.845, 0.2403, 0.865]), ("关闭", [0.4431, 0.9094, 0.5569, 0.9398]),
        ],
    };
    let close = game.see(2_000, &news);
    assert!(close.is_some_and(|(x, y)| (80..100).contains(&x) && (290..302).contains(&y)), "{close:?}");
    // A lost tap leaves the news open.
    assert_eq!(game.see(3_000, &news), close);
    assert_eq!(game.status(), Running);

    let closed = dialog("功能维护", "此功能维护中");
    game.see(1_000, &closed);
    game.see(300, &home());
    assert_eq!(game.status(), Running, "one picture is no proof");
    let taps = game.taps();
    for n in 0..5 {
        assert_eq!(game.status(), Running, "{n}");
        game.see(900, &closed);
        // An unread picture in between is no other page.
        game.see(100, &blank());
    }
    assert_eq!(game.status(), SessionRunStatus::paused(crate::MAINTENANCE));
    assert_eq!((game.taps(), game.launches()), (taps, 0));
}

/// One white button leads to the title. Titles and texts come from the client's own table.
fn notice(title: &'static str, body: &'static str) -> Page {
    dialog(title, body).button(MIDDLE, WHITE, "返回标题页面")
}

fn code(game: &Session) -> String {
    serde_json::to_value(game.status()).unwrap()["reason_code"].as_str().unwrap_or_default().into()
}

#[test]
fn a_lost_line_under_the_title_of_a_login_conflict_goes_back_to_the_title() {
    let mut game = Session::new(true);
    game.svc.runtime.lock().unwrap().ops.note_online();
    game.see(0, &home());
    let tap = game.see(1_000, &notice("连接冲突错误", "请在网络环境稳定后重试"));
    assert!(tap.is_some_and(|(x, y)| x.abs_diff(90) <= 2 && y.abs_diff(209) <= 3), "{tap:?}");
    game.see(5_000, &home());
    assert_eq!((game.status(), game.launches()), (Running, 0));
}

#[test]
fn a_login_conflict_that_cannot_be_read_is_held_after_a_second_look_and_never_restarted() {
    let unread = notice("连接冲突错误", "……");
    for online in [false, true] {
        let mut game = Session::new(true);
        if online { game.svc.runtime.lock().unwrap().ops.note_online(); }
        game.see(0, &home());
        for n in 0..5 {
            assert_eq!(game.status(), Running, "{n}");
            assert_eq!(game.see(1_000, &unread), None);
        }
        assert_eq!((game.status(), code(&game)), (SessionRunStatus::paused(crate::CONFLICT_UNREAD), "account_takeover".into()));
        for _ in 0..20 { game.see(10_000, &unread); }
        assert_eq!((game.taps(), game.launches()), (0, 0));
    }
    // The text that comes into view decides.
    let mut game = Session::new(true);
    game.svc.runtime.lock().unwrap().ops.note_online();
    game.see(0, &home());
    assert_eq!(game.see(1_000, &unread), None);
    assert!(game.see(1_000, &notice("连接冲突错误", "请在网络环境稳定后重试")).is_some());
}

#[test]
fn a_maintenance_is_waited_out_with_a_login_every_ten_minutes() {
    const MINUTE: u64 = 60_000;
    let down = notice("维护中", "服务器维护中，请您耐心等待。");
    for start_on_it in [false, true] {
        let mut game = Session::new(true);
        if !start_on_it { game.see(0, &home()); }
        for round in 0..6 * 4 {
            for _ in 0..19 {
                assert_eq!(game.see(MINUTE / 2, &down), None, "{round}");
                let state = game.svc.snapshot();
                assert_eq!((state.waiting.as_deref(), state.ops_decision.as_deref()), (Some(crate::WAIT_SERVER_MAINTENANCE), Some("WaitForServer")));
            }
            let tap = game.see(MINUTE, &down);
            assert!(tap.is_some_and(|(x, y)| x.abs_diff(90) <= 2 && y.abs_diff(209) <= 3), "{round} {tap:?}");
            // The login goes over the title page and its loading before the dialog comes again.
            let title = Page { paints: vec![([0.35, 0.76, 0.65, 0.78], WHITE)], text: vec![] };
            assert!(game.see_as(6_000, &title, Some(SceneId::TitleStart)).is_some(), "{round}");
            assert_eq!(game.see(3_000, &connecting()), None);
        }
        assert_eq!((game.status(), game.launches()), (Running, 0));
        // The next maintenance is not asked about at once.
        game.see(20_000, &home());
        game.see(20_000, &home());
        assert_eq!(game.svc.snapshot().waiting, None);
        assert_eq!(game.see(60 * MINUTE, &down), None);
    }
}

#[test]
fn what_only_the_player_can_settle_is_named_and_left_alone() {
    for (title, body, reason) in [
        ("应用程序版本更新", "检测到新版本", "game_update_required"),
        ("继承错误", "无法借用", "borrowed_parent_gone"),
        ("养成数据删除确认", "养成功能维护前的养成数据", "career_save_void"),
    ] {
        let page = dialog(title, body).button(LEFT, WHITE, "取消").button(RIGHT, GREEN, "删除数据");
        let mut game = Session::new(true);
        game.see(0, &home());
        for _ in 0..5 {
            assert_eq!(game.status(), Running);
            assert_eq!(game.see(1_000, &page), None);
        }
        assert_eq!((code(&game).as_str(), game.taps(), game.launches()), (reason, 0, 0));
        let (_, title, body) = crate::parity_ops::format_lifecycle_notice(&game.status(), false, None).unwrap();
        assert!(title == "脚本已暂停" && !body.contains("诊断"), "{body}");
    }
}

#[test]
fn consecutive_renewal_offers_only_take_the_left_exit() {
    let mut game = Session::new(true);
    game.see(0, &home());
    for (title, button) in [("优俊月享", "购买"), ("每日能量礼包", "购买礼包")] {
        let mut page = dialog(title, "现可购入").button(LEFT, WHITE, "取消").button(RIGHT, GREEN, button);
        page.paints.push(([0.012, 0.297, 0.988, 0.345], GREEN));
        page.text.extend(home().text);
        let tap = game.see(2_000, &page);
        assert!(tap.is_some_and(|(x, y)| x.abs_diff(50) <= 2 && y.abs_diff(209) <= 3), "{title}: {tap:?}");
        assert!(game.svc.snapshot().active_consumable.is_none());
    }
    // A clear home page with a visible, enabled career entry.
    let mut ready = home();
    ready.paints.push(([0.43, 0.82, 0.89, 0.89], GREEN));
    ready.paints.push(([0.65, 0.83, 0.73, 0.88], WHITE));
    let tap = game.see_as(2_000, &ready, Some(SceneId::Home));
    assert!(tap.is_some_and(|(x, y)| x > 75 && y > 260), "{tap:?} {:?}", game.svc.snapshot().latest_flow_intent);
    assert_eq!((game.status(), game.launches()), (Running, 0));
}

#[test]
fn the_training_pass_notice_on_the_main_page_is_closed() {
    let mut game = Session::new(true);
    game.see(0, &home());
    let mut page = dialog("训练通行证", "统计期间即将重置").button(LEFT, WHITE, "关闭").button(RIGHT, GREEN, "前往训练通行证");
    page.text.push(("现在可以购买高级通行证", [0.25, 0.52, 0.75, 0.545]));
    // The main page still shows around it.
    page.text.extend(home().text);
    let tap = game.see(2_000, &page);
    assert!(tap.is_some_and(|(x, y)| x.abs_diff(50) <= 2 && y.abs_diff(209) <= 3), "{tap:?} {:?}", game.svc.snapshot().latest_flow_intent);
}

/// 28 December, from the picture of a player.
#[test]
fn a_notice_about_exchange_points_on_the_main_page_is_closed() {
    let mut game = Session::new(true);
    game.see(0, &home());
    let mut page = dialog("兑换积分到期通知", "您持有至少200协助卡兑换积分").button(LEFT, WHITE, "关闭").button(RIGHT, GREEN, "前往招募");
    page.text.push(("招募开放期间结束后，兑换积分会转换为三叶草", [0.19, 0.52, 0.81, 0.545]));
    page.text.extend(home().text);
    let tap = game.see(2_000, &page);
    assert!(tap.is_some_and(|(x, y)| x.abs_diff(50) <= 2 && y.abs_diff(209) <= 3), "{tap:?} {:?}", game.svc.snapshot().latest_flow_intent);
}
