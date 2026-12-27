//! A session that starts behind the dialog for the career mode, page by page through the engine step.
//! Texts and places are those of pages recorded on 23 and 24 December.
use super::{CountingDevice, ScratchDir, hub_tests::session};
use crate::vision_prep::tests::{b, mk};
use crate::{DefaultFrameObserver, EngineService};
use std::path::Path;
use std::sync::Arc;
use uma_core::{ActionIntent, AppConfig, SceneId, ViewportMapper};

type Point = (i32, i32);
const HOME: Point = (361, 1251);
const DECK_START: Point = (413, 1081);
const CANCEL: Point = (201, 1184);
const START: Point = (518, 1181);
const MODE_ACCEPT: Point = (518, 1184);

#[derive(Clone, Copy, Debug)]
enum Page {
    Home,
    Scenario,
    /// The second card, 挑战训练员技能考试, is chosen.
    Mode,
    Deck,
    Confirm,
    /// The same page with the right tab open, which nobody has recorded.
    ConfirmAutomatic,
}

struct Game {
    svc: EngineService,
    dev: Arc<CountingDevice>,
    id: u64,
    seen: usize,
    _dir: ScratchDir,
}

impl Game {
    fn new(set: impl FnOnce(&mut AppConfig)) -> Self {
        let dir = ScratchDir::new();
        let mut cfg = AppConfig::default();
        cfg.prep.event_difficulty_tier = 1;
        set(&mut cfg);
        let (svc, dev) = session(cfg, &dir);
        let refs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
        svc.set_frame_observer(Some(DefaultFrameObserver::load_layouts_from_dir(&refs).unwrap().attach(&svc)));
        Self { svc, dev, id: 0, seen: 0, _dir: dir }
    }

    /// Shows a page 1.5 s after the last one, with every tap it caused.
    fn look(&mut self, page: Page) -> (ActionIntent, Vec<Point>) {
        let (green, dark) = ([100, 220, 30, 255], [30, 30, 30, 255]);
        let bar = [
            ("强化编成", [0.0403, 0.9656, 0.1708, 0.9875]), ("剧情", [0.2361, 0.9656, 0.3083, 0.9883]),
            ("招募", [0.8569, 0.9656, 0.9319, 0.9883]), ("主页", [0.4625, 0.9672, 0.5403, 0.9883]),
        ];
        let (rects, mut texts) = match page {
            Page::Home => (vec![], vec![("菜单", [0.8736, 0.0430, 0.9514, 0.0641])]),
            Page::Scenario => (
                vec![([0.30, 0.818, 0.70, 0.873], green), ([0.45, 0.835, 0.55, 0.850], dark)],
                vec![
                    ("选择剧本", [0.0292, 0.1281, 0.1528, 0.1500]),
                    ("剧本详情", [0.8569, 0.2477, 0.9708, 0.2695]),
                    ("“U.A.F.”开幕！", [0.4125, 0.6875, 0.693, 0.7125]),
                    ("继续", [0.4403, 0.8297, 0.5542, 0.8578]),
                    ("返回", [0.0653, 0.8320, 0.1583, 0.8555]),
                ],
            ),
            Page::Mode => (
                vec![
                    ([0.0, 0.0, 1.0, 1.0], [249, 249, 249, 255]), ([0.0, 0.0, 1.0, 0.02], dark),
                    ([0.52, 0.895, 0.915, 0.95], green), ([0.034, 0.2858, 0.06, 0.3008], [191, 233, 35, 255]),
                ],
                vec![
                    ("选择养成模式", [0.3694, 0.0391, 0.6333, 0.0648]),
                    ("普通模式", [0.2750, 0.1320, 0.4681, 0.1617]),
                    ("本次养成将为普通养成", [0.2778, 0.1898, 0.5750, 0.2102]),
                    ("不会挑战训练员技能考试", [0.2750, 0.2117, 0.6056, 0.2320]),
                    ("挑战训练员技能考试", [0.2722, 0.3133, 0.6958, 0.3391]),
                    ("剩余8天", [0.2569, 0.7852, 0.4222, 0.8078]),
                    ("确定", [0.6639, 0.9109, 0.7764, 0.9391]),
                    ("返回", [0.2236, 0.9117, 0.3347, 0.9375]),
                ],
            ),
            Page::Deck => (
                vec![([0.43, 0.818, 0.715, 0.872], green), ([0.45, 0.835, 0.63, 0.850], dark)],
                vec![
                    ("42/100", [0.3972, 0.0266, 0.5125, 0.0461]),
                    ("协助卡编成", [0.0278, 0.1273, 0.1819, 0.1523]),
                    ("卡组3", [0.0667, 0.1664, 0.1667, 0.1930]),
                    ("开始养成！", [0.4486, 0.8289, 0.6278, 0.8586]),
                    ("效果一览", [0.7917, 0.8297, 0.9361, 0.8570]),
                    ("返回", [0.0653, 0.8320, 0.1583, 0.8555]),
                ],
            ),
            Page::Confirm | Page::ConfirmAutomatic => (
                vec![
                    (if matches!(page, Page::Confirm) { [0.02, 0.153, 0.50, 0.185] } else { [0.50, 0.153, 0.98, 0.185] }, green),
                    ([0.52, 0.892, 0.92, 0.954], green), ([0.62, 0.915, 0.79, 0.930], dark),
                ],
                vec![
                    ("最终确认", [0.4111, 0.0375, 0.5903, 0.0672]),
                    ("普通养成", [0.1972, 0.1562, 0.3347, 0.1812]),
                    ("自主训练养成", [0.6375, 0.1578, 0.8417, 0.1805]),
                    ("消耗15训练值开始养成。是否确认执行？", [0.2278, 0.8195, 0.7611, 0.8406]),
                    ("训练值", [0.3319, 0.8555, 0.4306, 0.8758]),
                    ("42", [0.4819, 0.8562, 0.5403, 0.8750]),
                    ("27", [0.6181, 0.8562, 0.6667, 0.8758]),
                    ("取消", [0.2250, 0.9109, 0.3361, 0.9391]),
                    ("开始养成！", [0.6167, 0.9109, 0.7986, 0.9383]),
                ],
            ),
        };
        if matches!(page, Page::Home | Page::Scenario | Page::Deck) {
            texts.extend(bar);
        }
        self.id += 1;
        let now = 1_800_000_000_000 + self.id * 1_500;
        let mut frame = mk(720, 1280, &rects);
        (frame.frame_id, frame.captured_at_ms) = (self.id, now);
        let boxes = texts.iter().map(|(text, at)| b(text, *at, 720, 1280)).collect();
        self.svc.runtime.lock().unwrap().cached_ocr_frame = Some((frame.clone(), Arc::new(boxes)));
        let hint = if matches!(page, Page::Home) { SceneId::Home } else { SceneId::Unknown };
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        self.svc.runtime_bridge().step_observation_with_hint(&frame, &mapper, true, None, now, Some((hint, None)));
        let taps = self.dev.tap_points.lock().unwrap();
        let new = taps[self.seen..].to_vec();
        self.seen = taps.len();
        (self.svc.snapshot().latest_flow_intent.unwrap(), new)
    }

    fn taps(&mut self, page: Page, at: Point) {
        let (intent, taps) = self.look(page);
        assert!(matches!(taps[..], [p] if p.0.abs_diff(at.0) <= 3 && p.1.abs_diff(at.1) <= 3),
            "{page:?}: {intent:?} {taps:?}");
    }
}

#[test]
fn a_session_on_the_deck_page_goes_home_once_to_see_the_career_mode() {
    let mut game = Game::new(|_| {});
    game.taps(Page::Deck, HOME);
    game.look(Page::Home);
    game.taps(Page::Scenario, (360, 1081));
    game.taps(Page::Mode, MODE_ACCEPT);
    // The mode was seen in this run, so nothing else changes.
    game.taps(Page::Deck, DECK_START);
    game.taps(Page::Confirm, START);
}

#[test]
fn a_session_on_the_final_confirmation_leaves_it_without_a_start() {
    let mut game = Game::new(|_| {});
    game.taps(Page::Confirm, CANCEL);
    game.taps(Page::Deck, HOME);
    game.look(Page::Home);
    // Outside the event the game offers no mode, as recorded on 23 December before it began.
    // The career starts in the normal one.
    game.taps(Page::Scenario, (360, 1081));
    game.taps(Page::Deck, DECK_START);
    game.taps(Page::Confirm, START);
}

#[test]
fn choosing_the_exam_on_the_way_looks_for_its_dialog_again() {
    let mut game = Game::new(|cfg| cfg.prep.event_difficulty_tier = 0);
    game.look(Page::Home);
    game.taps(Page::Scenario, (360, 1081));
    let mut cfg = game.svc.config_snapshot();
    cfg.prep.event_difficulty_tier = 1;
    game.svc.update_config(cfg).unwrap();
    game.taps(Page::Confirm, CANCEL);
    game.taps(Page::Deck, HOME);
}

/// A pause, new settings or a restart of the game forget the mode.
#[test]
fn a_mode_that_was_forgotten_on_the_way_is_looked_up_again() {
    let mut game = Game::new(|_| {});
    game.taps(Page::Deck, HOME);
    for _ in 0..3 {
        game.look(Page::Home);
        game.taps(Page::Scenario, (360, 1081));
        game.taps(Page::Mode, MODE_ACCEPT);
        game.taps(Page::Deck, DECK_START);
        game.svc.runtime.lock().unwrap().invalidate_selections();
        game.taps(Page::Confirm, CANCEL);
        game.taps(Page::Deck, HOME);
    }
}

#[test]
fn a_final_confirmation_without_its_mode_is_left_before_anything_on_it_is_chosen() {
    for automatic in [false, true] {
        for page in [Page::Confirm, Page::ConfirmAutomatic] {
            let mut game = Game::new(|cfg| {
                cfg.parity.official_auto = automatic;
                cfg.prep.trainee_id = Some(100_101);
            });
            game.taps(page, CANCEL);
            game.taps(Page::Deck, HOME);
        }
    }
}

#[test]
fn a_start_that_needs_no_mode_is_not_left_and_a_kept_setup_looks_for_it_too() {
    let mut game = Game::new(|cfg| cfg.prep.event_difficulty_tier = 0);
    game.taps(Page::Deck, DECK_START);
    game.taps(Page::Confirm, START);
    let mut game = Game::new(|cfg| cfg.prep.preserve_current_parents_and_deck = true);
    // The borrowed card is lost on the way and borrowed again by the settings.
    game.taps(Page::Confirm, CANCEL);
    game.taps(Page::Deck, HOME);
}
