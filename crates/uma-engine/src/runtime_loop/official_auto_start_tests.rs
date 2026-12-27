//! The pages around the start of the automatic career, as recorded on 24 Dec.
use super::*;

/// 24 Dec: after the start the deck page was drawn again for three seconds, with its own start button.
#[test]
fn the_deck_page_shown_after_the_start_is_left_alone() {
    let deck = || ObservedControls { continue_button: Some((413, 1082)), ..Default::default() };
    let mut cfg = config();
    cfg.prep.preserve_current_parents_and_deck = true;
    let mut game = Game::new(cfg);
    game.start();
    assert_eq!(game.career(SceneId::PrepDeck, None, deck()), None);
    let intent = game.svc.snapshot().latest_flow_intent;
    assert!(matches!(&intent, Some(ActionIntent::Wait { reason, .. }) if reason == "await the career page"), "{intent:?}");
    // The questions the game asks after the tap are part of the start.
    game.taps(SECOND, QUESTION, RIGHT);
    assert_eq!(game.career(SceneId::PrepDeck, None, deck()), None);
    game.holds(5 * SECOND, Page::Playing("剩余 0:49:53"));
}

#[test]
fn the_double_price_is_set_on_the_tab_of_the_automatic_career() {
    let mut cfg = config();
    cfg.prep.double_tp_event = true;
    let mut game = Game::new(cfg);
    game.double = Some(false);
    game.taps(SECOND, Page::Manual, AUTOMATIC);
    game.taps(SECOND, Page::Automatic(Some(0)), (94, 959));
    game.double = Some(true);
    game.taps(SECOND, Page::Automatic(Some(0)), START);
    game.taps(SECOND, Page::Refused, LEFT);
    assert_eq!(game.see(30 * SECOND, Page::Automatic(Some(0))), None);
    assert!(format!("{:?}", game.svc.snapshot().latest_flow_intent).contains(WAIT_NATURAL_TP_REASON));
}

/// The recorded start page of a borrowed parent that costs coins. It names no TP price.
pub(super) fn coins_due(texts: &mut Vec<(&'static str, Place)>) {
    for (text, at) in texts.iter_mut().filter(|(text, _)| text.starts_with("消耗15训练值")) {
        (*text, *at) = ("是否消耗金币、训练值开始养成？", [0.2778, 0.7789, 0.7111, 0.8000]);
    }
    texts.extend([("消耗金币", [0.0958, 0.8172, 0.2264, 0.8398]), ("7,330", [0.3208, 0.8172, 0.4292, 0.8414]),
        ("金币", [0.5792, 0.8172, 0.6500, 0.8391])]);
}

/// The recorded pages between 编辑 and the loaded plan.
pub(super) fn plan_page(page: Page) -> Drawn {
    const GREEN: [u8; 4] = [120, 201, 11, 255];
    const WHITE: [u8; 4] = [250, 250, 250, 255];
    match page {
        Page::Calendar => (vec![([0.30, 0.895, 0.70, 0.955], WHITE), ([0.69, 0.83, 0.98, 0.87], GREEN)], vec![
            ("参赛计划", [0.41, 0.036, 0.59, 0.067]), ("我的参赛计划", [0.775, 0.8375, 0.961, 0.8625]), ("关闭", [0.4417, 0.909, 0.5583, 0.940]),
        ]),
        Page::Plans(first) => {
            const NAMES: [&str; 8] = ["我的参赛计划1", "我的参赛计划2", "我的参赛计划3", "我的参赛计划4",
                "我的参赛计划5", "我的参赛计划6", "我的参赛计划7", "我的参赛计划8"];
            let mut rects = vec![([0.30, 0.895, 0.70, 0.955], WHITE)];
            let mut texts = vec![("我的参赛计划", [0.37, 0.038, 0.63, 0.066]), ("关闭", [0.4417, 0.909, 0.5583, 0.940])];
            for (n, top) in [(first, 0.348), (first + 1, 0.587)] {
                rects.extend([([0.73, top + 0.028, 0.93, top + 0.070], WHITE), ([0.73, top + 0.082, 0.93, top + 0.124], GREEN)]);
                texts.extend([(NAMES[usize::from(n) - 1], [0.07, top, 0.26, top + 0.021]), ("保存至这里", [0.75, top + 0.040, 0.91, top + 0.061]),
                    ("启用", [0.79, top + 0.093, 0.88, top + 0.117])]);
            }
            (rects, texts)
        }
        Page::PlanLoaded => (vec![([0.30, 0.625, 0.70, 0.68], WHITE)], vec![
            ("参加的赛事设定完成", [0.3014, 0.3102, 0.7028, 0.3391]), ("已读取我的参赛计划", [0.3514, 0.4070, 0.6514, 0.4281]),
            ("关闭", [0.4417, 0.6367, 0.5583, 0.6695]),
        ]),
        Page::PlanQuestion(plan) => (vec![([0.085, 0.622, 0.475, 0.68], WHITE), ([0.525, 0.622, 0.915, 0.68], GREEN)], vec![
            ("“我的参赛计划”读取确认", [0.2375, 0.3055, 0.7681, 0.3391]), (plan, [0.1375, 0.3789, 0.3417, 0.4]),
            ("确定要读取“我的参赛计划”吗？", [0.2472, 0.5609, 0.7389, 0.5828]),
            ("确定", [0.6639, 0.6375, 0.775, 0.668]), ("取消", [0.2236, 0.6391, 0.3361, 0.6672]),
        ]),
        Page::PlanOverwrite(plan) => (vec![([0.085, 0.69, 0.475, 0.745], WHITE), ([0.525, 0.69, 0.915, 0.745], GREEN)], vec![
            ("当前比赛预约信息将被覆盖。是否确认执行？", [0.1611, 0.2969, 0.825, 0.3172]), (plan, [0.1417, 0.3305, 0.3417, 0.3477]),
            ("取消", [0.2264, 0.7, 0.3347, 0.7281]), ("启用", [0.6667, 0.7, 0.7722, 0.7281]),
        ]),
        _ => unreachable!("drawn with the other pages"),
    }
}

const EDIT: Point = (626, 614);
const STORED: Point = (625, 1088);
const CLOSE: Point = (360, 1183);

fn with_plan(number: u8) -> Game {
    let mut cfg = config();
    cfg.parity.official.race_plan = Some(number);
    let mut game = Game::new(cfg);
    game.device.may_swipe.store(true, Ordering::Relaxed);
    game.taps(SECOND, Page::Manual, AUTOMATIC);
    game.taps(SECOND, Page::Automatic(Some(0)), EDIT);
    game.taps(SECOND, Page::Calendar, STORED);
    game
}

impl Game {
    /// The list stands still in this picture. Returns how far the finger went, up is negative.
    fn swipes(&mut self, first: u8) -> i32 {
        assert_eq!(self.see(300, Page::Plans(first)), None);
        assert_eq!(self.see(300, Page::Plans(first)), None);
        match self.svc.snapshot().latest_flow_intent {
            Some(ActionIntent::Swipe { y1, y2, .. }) => y2 - y1,
            other => panic!("{first}: {other:?}"),
        }
    }
}

/// 25 Dec: 启用 was answered by 参加的赛事设定完成 over the same list.
#[test]
fn the_stored_race_plan_is_loaded_once_before_the_start() {
    let mut game = with_plan(2);
    // The list can still move in its first picture.
    assert_eq!(game.see(SECOND, Page::Plans(1)), None);
    game.taps(300, Page::Plans(1), (601, 886));
    game.taps(2 * SECOND, Page::PlanLoaded, (360, 836));
    game.taps(2 * SECOND, Page::Plans(1), CLOSE);
    game.taps(2 * SECOND, Page::Calendar, CLOSE);
    game.taps(2 * SECOND, Page::Automatic(Some(0)), START);
    game.holds(5 * SECOND, Page::Playing("剩余 0:49:53"));
}

#[test]
fn a_plan_further_down_is_scrolled_to() {
    let mut game = with_plan(5);
    for first in 1..=3 {
        assert!(game.swipes(first) < 0);
        // The same picture right after the swipe is not swiped again.
        assert_eq!(game.see(300, Page::Plans(first)), None);
        assert!(matches!(game.svc.snapshot().latest_flow_intent, Some(ActionIntent::Wait { .. })));
    }
    // Too far, so back.
    assert!(game.swipes(6) > 0);
    assert_eq!(game.see(300, Page::Plans(4)), None);
    game.taps(300, Page::Plans(4), (601, 886));
}

#[test]
fn without_a_chosen_plan_nothing_is_loaded() {
    let mut game = Game::new(config());
    game.taps(SECOND, Page::Plans(1), CLOSE);
    game.taps(2 * SECOND, Page::Calendar, CLOSE);
    game.taps(2 * SECOND, Page::Manual, AUTOMATIC);
    game.taps(SECOND, Page::Automatic(Some(0)), START);
}

#[test]
fn a_plan_that_does_not_exist_stops_before_the_start() {
    let mut game = with_plan(8);
    for _ in 0..20 { game.see(2 * SECOND, Page::Plans(3)); }
    assert!(matches!(game.status(), SessionRunStatus::Paused { reason, .. } if reason == crate::scenarios::RACE_PLAN_MISSING));
}

/// 25 Dec: with other races booked 启用 asks first, and closing its receipt closes the list as well.
#[test]
fn the_chosen_plan_replaces_the_booked_races_and_no_other_plan_does() {
    let mut game = with_plan(2);
    assert_eq!(game.see(SECOND, Page::Plans(1)), None);
    game.taps(300, Page::Plans(1), (601, 886));
    game.taps(2 * SECOND, Page::PlanOverwrite("我的参赛计划1"), (202, 914));
    assert_eq!(game.see(2 * SECOND, Page::Plans(1)), None);
    game.taps(300, Page::Plans(1), (601, 886));
    game.taps(2 * SECOND, Page::PlanOverwrite("我的参赛计划2"), (518, 914));
    game.taps(2 * SECOND, Page::PlanLoaded, (360, 836));
    game.taps(2 * SECOND, Page::Calendar, CLOSE);
    game.taps(2 * SECOND, Page::Automatic(Some(0)), START);
}

/// The game may offer the plan of an earlier career.
#[test]
fn a_question_about_another_plan_than_the_chosen_one_is_declined() {
    for (chosen, answer) in [(None, RIGHT), (Some(2), RIGHT), (Some(5), LEFT)] {
        let mut cfg = config();
        cfg.parity.official.race_plan = chosen;
        let mut game = Game::new(cfg);
        game.taps(SECOND, Page::Manual, AUTOMATIC);
        game.taps(SECOND, RACE_PLAN, answer);
        game.taps(2 * SECOND, Page::Automatic(Some(0)), if chosen.is_some() { EDIT } else { START });
    }
}
