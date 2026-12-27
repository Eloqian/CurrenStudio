//! A start without enough TP, page by page through the engine step. The texts and places of the
//! deck page and the final confirmation are those of recorded pages. The dialog is not recorded yet.
use super::{CountingDevice, ScratchDir, hub_tests::session};
use crate::scenarios::WAIT_NATURAL_TP_REASON;
use crate::vision_prep::tests::{b, mk};
use crate::{DefaultFrameObserver, EngineService, SessionRunStatus, StallLevel};
use std::path::Path;
use std::sync::Arc;
use uma_core::{ActionIntent, AppConfig, SceneId, ViewportMapper};

const W: u32 = 720;
const H: u32 = 1280;
const MINUTE: u64 = 60_000;
const DECK_START: (i32, i32) = (412, 1081);
const START: (i32, i32) = (518, 1181);
const NO: (i32, i32) = (201, 838);
const RESTORE: (i32, i32) = (522, 838);
const CLOSE: (i32, i32) = (360, 1182);

#[derive(Clone, Copy, Debug)]
enum Page {
    /// Balance in the top bar, when it can be read.
    Deck(Option<u16>),
    /// Balance before and after a price of 15.
    Confirm(u16, u16),
    Refused(&'static str),
    /// The list of items without a drink to use: one with none left, or no such row.
    NoDrinks { row: bool },
    /// The same dialog with its white button in sight but without a readable label.
    RefusedUnlabelled,
    /// The list of recovery items, which the game can open in place of the dialog.
    Items,
    /// Recorded on 24 December, the first drink the script ever took.
    RefusedTwoPrices,
    DrinkList,
    DrinkConfirm,
    /// The same dialog 0.3 s after it began to open, and as the lost tap of that day left it.
    DrinkOpening,
    /// The same dialog earlier still, with its buttons and nothing else.
    DrinkBlank,
    /// Recorded on 24 December.
    Restored,
    NewDay,
    Home,
}

struct Game {
    svc: EngineService,
    dev: Arc<CountingDevice>,
    now: u64,
    id: u64,
    seen: usize,
    _dir: ScratchDir,
}

impl Game {
    fn new() -> Self { Self::with(uma_core::TpRecoveryPolicy::Wait) }

    fn with(policy: uma_core::TpRecoveryPolicy) -> Self {
        let dir = ScratchDir::new();
        let mut cfg = AppConfig::default();
        cfg.prep.tp_recovery = policy;
        let (svc, dev) = session(cfg, &dir);
        let refs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
        svc.set_frame_observer(Some(DefaultFrameObserver::load_layouts_from_dir(&refs).unwrap().attach(&svc)));
        Self { svc, dev, now: 1_800_000_000_000, id: 0, seen: 0, _dir: dir }
    }

    /// Show a page some time after the last one. The pixels of a page never change.
    fn look(&mut self, after_ms: u64, page: Page) -> (ActionIntent, Option<(i32, i32)>) {
        self.now += after_ms;
        self.id += 1;
        let (green, dark) = ([100, 220, 30, 255], [30, 30, 30, 255]);
        let (rects, texts): (Vec<_>, Vec<(String, _)>) = match page {
            Page::Deck(tp) => {
                let mut texts = vec![
                    ("剩余0：00:005/5".into(), [0.6139, 0.0273, 0.7972, 0.0477]),
                    ("剩余01:09".into(), [0.2847, 0.0320, 0.3847, 0.0469]),
                    ("协助卡编成".into(), [0.0292, 0.1281, 0.1806, 0.1500]),
                    ("返回".into(), [0.0653, 0.8320, 0.1583, 0.8555]),
                    ("开始养成！".into(), [0.4486, 0.8289, 0.6361, 0.8586]),
                ];
                texts.extend(tp.map(|n| (format!("{n}/100"), [0.4056, 0.0266, 0.5125, 0.0461])));
                (vec![([0.43, 0.818, 0.715, 0.872], green), ([0.45, 0.835, 0.63, 0.850], dark)], texts)
            }
            Page::Confirm(before, after) => (
                vec![([0.52, 0.892, 0.92, 0.954], green), ([0.62, 0.915, 0.79, 0.930], dark)],
                vec![
                    ("最终确认".into(), [0.4111, 0.0375, 0.5903, 0.0672]),
                    ("消耗15训练值开始养成。是否确认执行？".into(), [0.2278, 0.8195, 0.7611, 0.8406]),
                    ("训练值".into(), [0.3319, 0.8555, 0.4292, 0.8758]),
                    (before.to_string(), [0.4847, 0.8570, 0.5278, 0.8742]),
                    (after.to_string(), [0.6250, 0.8570, 0.6653, 0.8742]),
                    ("取消".into(), [0.2250, 0.9109, 0.3361, 0.9391]),
                    ("开始养成！".into(), [0.6167, 0.9109, 0.7986, 0.9383]),
                ],
            ),
            Page::Refused(text) => (
                vec![([0.55, 0.62, 0.90, 0.68], green)],
                vec![
                    ("确认".into(), [0.45, 0.31, 0.55, 0.34]),
                    (text.into(), [0.30, 0.47, 0.70, 0.49]),
                    ("是否回复训练值？".into(), [0.36, 0.52, 0.63, 0.54]),
                    ("否".into(), [0.26, 0.64, 0.30, 0.67]),
                    ("回复".into(), [0.67, 0.64, 0.78, 0.67]),
                ],
            ),
            Page::NoDrinks { row } => {
                let mut texts = vec![
                    ("回复训练值".into(), [0.35, 0.04, 0.65, 0.07]),
                    ("宝石".into(), [0.20, 0.12, 0.30, 0.14]),
                    ("使用".into(), [0.76, 0.13, 0.88, 0.15]),
                    ("关闭".into(), [0.43, 0.91, 0.57, 0.94]),
                ];
                if row {
                    texts.push(("能量饮料30".into(), [0.20, 0.23, 0.40, 0.25]));
                    texts.push(("持有数量0".into(), [0.42, 0.23, 0.58, 0.25]));
                }
                // The list covers the whole page, unlike the dialog before it.
                (vec![([0.0, 0.10, 1.0, 0.12], dark), ([0.0, 0.30, 1.0, 0.85], dark)], texts)
            }
            Page::RefusedUnlabelled => (
                vec![([0.55, 0.62, 0.90, 0.68], green)],
                vec![
                    ("还需3训练值才可开始养成".into(), [0.30, 0.47, 0.70, 0.49]),
                    ("是否回复训练值？".into(), [0.36, 0.52, 0.63, 0.54]),
                    ("回复".into(), [0.67, 0.64, 0.78, 0.67]),
                ],
            ),
            Page::Items => (
                vec![],
                vec![
                    ("回复训练值".into(), [0.39, 0.04, 0.61, 0.07]),
                    ("能量饮料30".into(), [0.208, 0.214, 0.397, 0.238]),
                    ("使用".into(), [0.805, 0.24, 0.889, 0.262]),
                    ("关闭".into(), [0.45, 0.91, 0.55, 0.936]),
                ],
            ),
            Page::RefusedTwoPrices => (
                vec![([0.52, 0.622, 0.92, 0.683], green)],
                vec![
                    ("确认".into(), [0.45, 0.3086, 0.55, 0.3398]),
                    ("※如使用活动加速，还需20训练值".into(), [0.2417, 0.4898, 0.7611, 0.5133]),
                    ("还需5训练值才可开始养成".into(), [0.3042, 0.4648, 0.6986, 0.4883]),
                    ("是否回复训练值？".into(), [0.3625, 0.5148, 0.6264, 0.5383]),
                    ("否".into(), [0.2583, 0.6398, 0.3042, 0.6664]),
                    ("回复".into(), [0.66, 0.6398, 0.78, 0.6664]),
                ],
            ),
            Page::DrinkList => {
                let mut texts = vec![
                    ("回复训练值".into(), [0.3889, 0.0367, 0.6125, 0.0672]),
                    ("关闭".into(), [0.4431, 0.9094, 0.5569, 0.9398]),
                ];
                for (i, (name, stock)) in [("宝石", "591"), ("能量饮料30", "748"), ("星之果实", "7")].into_iter().enumerate() {
                    let y = 0.1055 + 0.1074 * i as f64;
                    texts.push((name.into(), [0.2069, y, 0.3972, y + 0.0234]));
                    texts.push(("使用".into(), [0.8042, y + 0.0253, 0.8903, y + 0.0490]));
                    texts.push(("持有数".into(), [0.2417, y + 0.0346, 0.3292, y + 0.0523]));
                    texts.push((stock.into(), [0.3792, y + 0.0340, 0.4472, y + 0.0526]));
                    texts.push(("训练值回复".into(), [0.2153, y + 0.0582, 0.3528, y + 0.0761]));
                    texts.push(("30".into(), [0.3764, y + 0.0590, 0.4236, y + 0.0761]));
                }
                (vec![([0.0, 0.55, 1.0, 0.85], dark)], texts)
            }
            Page::DrinkConfirm | Page::DrinkOpening => (
                {
                    let (brown, pale) = ([121, 64, 22, 255], [238, 233, 229, 255]);
                    let ink = if matches!(page, Page::DrinkOpening) { pale } else { brown };
                    vec![([0.52, 0.688, 0.92, 0.747], green), ([0.0, 0.80, 1.0, 1.0], dark),
                        ([0.25, 0.715, 0.26, 0.720], brown), ([0.45, 0.385, 0.46, 0.390], ink)]
                },
                vec![
                    ("回复训练值".into(), [0.3903, 0.2437, 0.6125, 0.2719]),
                    ("能量饮料30".into(), [0.4069, 0.3766, 0.5931, 0.3992]),
                    ("喝下它恢复精力吧！".into(), [0.3847, 0.4125, 0.6069, 0.4336]),
                    ("使用后训练值回复30点。".into(), [0.3528, 0.4289, 0.6375, 0.4500]),
                    ("40/100".into(), [0.5292, 0.4875, 0.6403, 0.5055]),
                    ("剩余06：56".into(), [0.3625, 0.4883, 0.4833, 0.5062]),
                    ("最小".into(), [0.1000, 0.4922, 0.1667, 0.5141]),
                    ("最大".into(), [0.8361, 0.4922, 0.9056, 0.5141]),
                    ("+".into(), [0.7056, 0.4945, 0.7528, 0.5172]),
                    ("748".into(), [0.4972, 0.5883, 0.5944, 0.6078]),
                    ("747".into(), [0.7611, 0.5883, 0.8250, 0.6070]),
                    ("持有数".into(), [0.2153, 0.5898, 0.2986, 0.6070]),
                    ("超过最大训练值（100）时将叠加".into(), [0.2778, 0.6156, 0.7250, 0.6367]),
                    ("取消".into(), [0.2250, 0.7047, 0.3361, 0.7328]),
                    ("确定".into(), [0.6667, 0.7047, 0.7764, 0.7328]),
                ],
            ),
            Page::DrinkBlank => (
                vec![([0.52, 0.688, 0.92, 0.747], green), ([0.0, 0.80, 1.0, 1.0], dark)],
                vec![
                    ("回复训练值".into(), [0.3875, 0.2406, 0.6125, 0.2687]),
                    ("确定".into(), [0.6639, 0.7039, 0.7819, 0.7359]),
                    ("取消".into(), [0.2208, 0.7055, 0.3347, 0.7352]),
                ],
            ),
            Page::Restored => (
                vec![([0.0, 0.10, 1.0, 0.20], dark)],
                vec![
                    ("回复训练值".into(), [0.3889, 0.3086, 0.6125, 0.3391]),
                    ("使用1个能量饮料30".into(), [0.3444, 0.4820, 0.6556, 0.5078]),
                    ("回复30训练值".into(), [0.3917, 0.5070, 0.6111, 0.5297]),
                    ("12/100".into(), [0.4514, 0.5359, 0.5542, 0.5555]),
                    ("42/100".into(), [0.7597, 0.5359, 0.8722, 0.5555]),
                    ("训练值".into(), [0.1583, 0.5477, 0.2375, 0.5672]),
                    ("748".into(), [0.4819, 0.5773, 0.5625, 0.5984]),
                    ("747".into(), [0.7986, 0.5773, 0.8722, 0.5984]),
                    ("持有数".into(), [0.1556, 0.5789, 0.2417, 0.5984]),
                    ("关闭".into(), [0.4431, 0.6383, 0.5569, 0.6687]),
                ],
            ),
            Page::NewDay => (
                vec![([0.30, 0.62, 0.70, 0.68], green)],
                vec![
                    ("日期变化".into(), [0.40, 0.31, 0.60, 0.34]),
                    ("日期发生了变化".into(), [0.30, 0.47, 0.70, 0.49]),
                    ("确定".into(), [0.45, 0.64, 0.55, 0.67]),
                ],
            ),
            Page::Home => (vec![], vec![("主页".into(), [0.45, 0.96, 0.55, 0.99])]),
        };
        let mut frame = mk(W, H, &rects);
        (frame.frame_id, frame.captured_at_ms) = (self.id, self.now);
        let boxes = texts.iter().map(|(text, at)| b(text, *at, W, H)).collect();
        self.svc.runtime.lock().unwrap().cached_ocr_frame = Some((frame.clone(), Arc::new(boxes)));
        let hint = if matches!(page, Page::Home) { SceneId::Home } else { SceneId::Unknown };
        let mapper = ViewportMapper::from_size(W, H).unwrap();
        self.svc.runtime_bridge()
            .step_observation_with_hint(&frame, &mapper, true, None, self.now, Some((hint, None)));
        let taps = self.dev.tap_points.lock().unwrap();
        let tap = taps.get(self.seen).copied();
        assert!(taps.len() <= self.seen + 1);
        self.seen = taps.len();
        (self.svc.snapshot().latest_flow_intent.unwrap(), tap)
    }

    fn taps(&mut self, after_ms: u64, page: Page, at: (i32, i32)) {
        let (intent, tap) = self.look(after_ms, page);
        assert!(tap.is_some_and(|p| p.0.abs_diff(at.0) <= 3 && p.1.abs_diff(at.1) <= 3), "{page:?}: {intent:?} {tap:?}");
    }

    /// The declared wait, without input and without a stall.
    fn holds(&mut self, after_ms: u64, page: Page) {
        let (intent, tap) = self.look(after_ms, page);
        assert!(matches!(&intent, ActionIntent::Wait { reason, .. } if reason == WAIT_NATURAL_TP_REASON),
            "{page:?} at {}: {intent:?}", self.now);
        let state = self.svc.snapshot();
        assert_eq!((tap, state.run_status), (None, SessionRunStatus::Running));
        assert_eq!(state.watchdog_stall.unwrap().level, StallLevel::Healthy);
    }
}

#[test]
fn a_refused_start_waits_for_the_missing_points_and_then_starts_by_itself() {
    let mut game = Game::new();
    game.taps(0, Page::Deck(Some(12)), DECK_START);
    // The old page stays for a moment, then the dialog comes late.
    assert_eq!(game.look(500, Page::Deck(Some(12))).1, None);
    let refused = Page::Refused("还需3训练值才可开始养成");
    game.taps(400, refused, NO);
    // The game has not answered yet. Only then was the tap lost.
    assert_eq!(game.look(600, refused).1, None);
    game.taps(2_000, refused, NO);

    game.holds(400, Page::Deck(Some(12)));
    for step in 1..=22 {
        game.holds(30_000, Page::Deck(Some(12 + step / 20)));
    }
    // No picture for some minutes, the new day, and the way back after the game was opened again.
    game.holds(4 * MINUTE, Page::Deck(Some(13)));
    game.look(1_000, Page::NewDay);
    {
        let mut rt = game.svc.runtime.lock().unwrap();
        assert_eq!(rt.recovery.take_relaunch_allowed(game.now), Ok(true));
        rt.reset_scene_history();
    }
    game.look(5_000, Page::Home);
    for _ in 0..20 {
        game.holds(30_000, Page::Deck(Some(13)));
    }
    game.taps(1_000, Page::Deck(Some(15)), DECK_START);
    game.taps(1_000, Page::Confirm(15, 0), START);
    assert_eq!(game.svc.snapshot().run_status, SessionRunStatus::Running);
}

#[test]
fn an_empty_stock_of_drinks_is_waited_out_like_no_item_at_all() {
    for row in [true, false] {
        let mut game = Game::with(uma_core::TpRecoveryPolicy::DrinkOnly);
        // A low balance alone starts no wait: a drink may be there.
        game.taps(0, Page::Deck(Some(13)), DECK_START);
        game.taps(1_000, Page::Refused("还需2训练值才可开始养成"), RESTORE);
        game.taps(1_000, Page::NoDrinks { row }, CLOSE);
        for _ in 0..39 {
            game.holds(30_000, Page::Deck(Some(13)));
        }
        game.taps(31_000, Page::Deck(Some(13)), DECK_START);
        // Points came from elsewhere.
        game.taps(1_000, Page::Confirm(15, 0), START);
        assert_eq!(game.svc.snapshot().run_status, SessionRunStatus::Running);
    }
}

#[test]
fn one_drink_is_taken_and_the_career_starts() {
    let mut game = Game::with(uma_core::TpRecoveryPolicy::DrinkOnly);
    game.taps(0, Page::Deck(Some(10)), DECK_START);
    game.taps(1_500, Page::RefusedTwoPrices, (518, 836));
    game.taps(1_500, Page::DrinkList, (610, 319));
    game.taps(1_500, Page::DrinkConfirm, (519, 920));
    assert!(game.svc.snapshot().active_consumable.is_some_and(|tx| tx.action_key.starts_with("prep-tp-drink-1-tp30-")));
    // The confirmation stays for a moment. One drink was wanted, not two.
    assert_eq!(game.look(400, Page::DrinkConfirm).1, None);
    game.taps(1_500, Page::Restored, (360, 836));
    assert!(game.svc.snapshot().active_consumable.is_none());
    game.taps(1_500, Page::Deck(Some(40)), DECK_START);
    game.taps(1_000, Page::Confirm(40, 25), START);
}

#[test]
fn a_dialog_that_is_still_opening_gets_no_drink_confirmed() {
    let mut game = Game::with(uma_core::TpRecoveryPolicy::DrinkOnly);
    game.taps(0, Page::DrinkList, (610, 319));
    assert_eq!(game.look(100, Page::DrinkBlank).1, None);
    for _ in 0..3 {
        assert_eq!(game.look(300, Page::DrinkOpening).1, None);
        assert!(game.svc.snapshot().active_consumable.is_none());
    }
    game.taps(300, Page::DrinkConfirm, (519, 920));
}

#[test]
fn a_lost_drink_is_settled_as_not_taken_and_confirmed_again() {
    let pending = |game: &Game| game.svc.snapshot().active_consumable.is_some();
    let unanswered = |game: &mut Game| for _ in 0..20 {
        assert_eq!(game.look(1_000, Page::DrinkConfirm).1, None);
        assert!(pending(game), "the server may still answer");
    };
    for lost in 1..=3 {
        let mut game = Game::with(uma_core::TpRecoveryPolicy::DrinkOnly);
        game.taps(0, Page::DrinkList, (610, 319));
        game.taps(1_500, Page::DrinkConfirm, (519, 920));
        for _ in 0..lost.min(2) {
            unanswered(&mut game);
            // The stock on the dialog has not moved, so no drink was taken.
            game.taps(1_500, Page::DrinkConfirm, (519, 920));
        }
        if lost == 3 {
            // After a minute the watchdog takes over. Nothing pending keeps it from the restart.
            unanswered(&mut game);
            assert_eq!(game.look(1_500, Page::DrinkConfirm).1, None);
            assert!(!pending(&game));
            continue;
        }
        game.taps(1_500, Page::Restored, (360, 836));
        assert!(!pending(&game));
        game.taps(1_500, Page::Deck(Some(40)), DECK_START);
    }
}

#[test]
fn a_drink_is_not_called_lost_because_the_computer_slept() {
    let mut game = Game::with(uma_core::TpRecoveryPolicy::DrinkOnly);
    game.taps(0, Page::DrinkList, (610, 319));
    game.taps(1_500, Page::DrinkConfirm, (519, 920));
    // One picture before the sleep and the first ones after it. Then the clock is set back.
    assert_eq!(game.look(1_000, Page::DrinkConfirm).1, None);
    for awake in [game.now + 60_000, game.now] {
        game.now = awake;
        for _ in 0..20 {
            assert_eq!(game.look(1_000, Page::DrinkConfirm).1, None);
            assert!(game.svc.snapshot().active_consumable.is_some(), "the server may still answer");
        }
    }
    game.taps(1_000, Page::DrinkConfirm, (519, 920));
}

/// 24 December, 13:40:46: the dialog was open, and a start that did not remember choosing it stood still.
#[test]
fn a_start_in_front_of_an_open_confirmation_takes_the_drink_it_names() {
    let mut game = Game::with(uma_core::TpRecoveryPolicy::DrinkOnly);
    game.taps(0, Page::DrinkConfirm, (519, 920));
    game.taps(1_500, Page::Restored, (360, 836));
}

#[test]
fn without_readable_numbers_the_start_is_asked_for_once_per_point() {
    let mut game = Game::new();
    // Shorter than the wait. A session that has a start ahead of it is not idle.
    let mut ops = AppConfig::default().ops;
    ops.sleep_after_minutes = Some(6);
    game.svc.runtime.lock().unwrap().ops = crate::OpsPolicyState::new(&ops, game.now);
    game.taps(0, Page::Deck(None), DECK_START);
    for _ in 0..3 {
        // The confirmation can be the page that is refused.
        game.taps(1_000, Page::Refused("训练值不足"), NO);
        for _ in 0..19 {
            game.holds(30_000, Page::Deck(None));
        }
        game.taps(30_000, Page::Deck(None), DECK_START);
    }
    assert_eq!(game.seen, 7);
}

#[test]
fn a_refusal_that_opens_the_item_list_is_no_endless_round_of_taps() {
    let mut game = Game::new();
    game.taps(0, Page::Deck(None), DECK_START);
    for _ in 0..2 {
        game.taps(1_000, Page::Items, CLOSE);
        for _ in 0..19 {
            game.holds(30_000, Page::Deck(None));
        }
        game.taps(30_000, Page::Deck(None), DECK_START);
    }
}

#[test]
fn the_white_button_opposite_the_recovery_is_the_exit_when_its_label_is_unread() {
    let mut game = Game::new();
    game.taps(0, Page::Deck(Some(12)), DECK_START);
    game.taps(1_000, Page::RefusedUnlabelled, (198, 838));
    game.holds(400, Page::Deck(Some(12)));
}

#[test]
fn the_first_picture_after_the_wait_is_no_stall_however_late_it_comes() {
    let mut game = Game::new();
    game.taps(0, Page::Deck(Some(14)), DECK_START);
    game.taps(1_000, Page::Refused("还需1训练值才可开始养成"), NO);
    for _ in 0..19 {
        game.holds(30_000, Page::Deck(Some(14)));
    }
    game.taps(4 * MINUTE, Page::Deck(Some(15)), DECK_START);
}

#[test]
fn a_shortage_at_the_end_of_a_career_does_not_hold_the_next_one() {
    let mut game = Game::new();
    game.taps(0, Page::Refused("还需30训练值才可继续"), NO);
    game.svc.runtime.lock().unwrap().vision_tracker.note_run_completed();
    game.look(MINUTE, Page::Home);
    game.taps(1_000, Page::Deck(None), DECK_START);
}

#[test]
fn a_refusal_on_the_final_confirmation_is_waited_out_there() {
    let mut game = Game::new();
    game.taps(0, Page::Deck(None), DECK_START);
    game.taps(1_000, Page::Confirm(15, 0), START);
    game.taps(1_000, Page::Refused("还需2训练值才可开始养成"), NO);
    for _ in 0..39 {
        game.holds(30_000, Page::Confirm(15, 0));
    }
    game.taps(30_000, Page::Confirm(15, 0), START);
}

#[test]
fn a_game_that_froze_during_the_wait_is_noticed_by_the_unanswered_start() {
    let mut game = Game::new();
    game.taps(0, Page::Deck(Some(14)), DECK_START);
    game.taps(1_000, Page::Refused("还需1训练值才可开始养成"), NO);
    for _ in 0..19 {
        game.holds(30_000, Page::Deck(Some(14)));
    }
    // The picture stands still. The wait still ends in time, and nobody answers the tap.
    game.taps(30_000, Page::Deck(Some(14)), DECK_START);
    for _ in 0..70 {
        game.look(1_300, Page::Deck(Some(14)));
    }
    assert_ne!(game.svc.snapshot().run_status, SessionRunStatus::Running);
}
