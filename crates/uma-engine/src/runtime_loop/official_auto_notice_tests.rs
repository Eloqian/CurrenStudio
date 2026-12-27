//! What the servers can say around an automatic career. The texts are the client's, the places those
//! of the recorded login conflict.
use super::*;

const EXIT: Point = (360, 836);

fn notice(game: &mut Game, title: &str, lines: &[&str]) -> Option<Point> {
    let mut boxes = vec![
        b(title, [0.38, 0.3094, 0.62, 0.3383], W, H), b("返回标题页面", [0.3778, 0.6406, 0.6222, 0.6656], W, H),
    ];
    boxes.extend(lines.iter().zip([0.4773, 0.5023]).map(|(text, y)| b(text, [0.25, y, 0.75, y + 0.0235], W, H)));
    game.id += 1;
    let frame = mk(W, H, &[([0.012, 0.345, 0.988, 0.705], [250, 250, 250, 255])]);
    game.show(SECOND, frame, boxes, (SceneId::Unknown, None))
}

#[test]
fn new_data_or_a_lost_line_at_the_end_of_the_wait_does_not_lose_the_career() {
    for (title, lines) in [
        ("数据更新", ["检测到新的数据", "即将返回标题页面"]),
        ("连接冲突错误", ["即将返回标题界面", "请在网络环境稳定后重试"]),
    ] {
        let mut game = Game::new(config());
        game.svc.runtime.lock().unwrap().ops.note_online();
        game.read_time("①还有0:35:58");
        game.holds_for(37, RUNNING);
        game.taps(MINUTE, RUNNING, CAREER);
        // The tap was the first request to the server in half an hour.
        let tap = notice(&mut game, title, &lines);
        assert!(tap.is_some_and(|p| p.0.abs_diff(EXIT.0) <= 4 && p.1.abs_diff(EXIT.1) <= 4), "{title}: {tap:?}");
        game.see(5 * SECOND, RUNNING);
        game.taps(5 * SECOND, RUNNING, CAREER);
        game.taps(SECOND, Page::Dialog("还有0:00:00"), RIGHT);
        assert_eq!((game.status(), game.launches()), (Running, 0));
    }
}

#[test]
fn a_parent_lost_at_the_start_and_a_save_lost_in_a_maintenance_are_named() {
    for (title, lines, code) in [
        ("继承错误", ["因出借继承优俊少女的训练员已更换优俊少女代表，", "无法借用"], "borrowed_parent_gone"),
        ("养成数据删除确认", ["养成功能维护前的养成数据", "无法继续使用"], "career_save_void"),
    ] {
        let mut game = Game::new(config());
        game.start();
        for _ in 0..5 { assert_eq!(notice(&mut game, title, &lines), None); }
        let state = serde_json::to_value(game.svc.snapshot()).unwrap();
        assert_eq!((&state["run_status"]["reason_code"], game.launches()), (&code.into(), 0));
    }
}

#[test]
fn a_start_goes_on_when_the_doubled_event_is_over() {
    let mut cfg = config();
    cfg.prep.double_tp_event = true;
    for coins in [false, true] {
        let mut game = Game::new(cfg.clone());
        game.coins = coins;
        game.taps(0, Page::Manual, AUTOMATIC);
        game.taps(SECOND, Page::Automatic(Some(0)), START);
        assert_eq!((game.status(), game.launches()), (Running, 0));
    }
}
