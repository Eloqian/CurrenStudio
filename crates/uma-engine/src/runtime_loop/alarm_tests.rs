//! Retries of a lost race, from its registration through the frame loop and the journal.
use super::*;
use crate::AlarmControls;
use uma_vision::ObservedRaceGrade::{self as Grade, G1, G2, Maiden, Special};
use SceneId::{AlarmPrompt, CultivationLobby, Home, RaceEntry, RaceResult, TitleStart};

const RETRY: i32 = 15;
const GIVE_UP: i32 = 13;
const ACCEPT: i32 = 14;
const NEXT: i32 = 9;

fn cfg() -> AppConfig {
    let mut cfg = AppConfig::default();
    cfg.parity.alarm_date_policy.enabled = true;
    cfg.races.max_alarms_per_run = 3;
    cfg.races.max_alarms_per_race = 2;
    cfg.races.alarm_phase = uma_core::AlarmPhase::G1Only;
    cfg
}

fn standings() -> ObservedControls {
    let mut page = ObservedControls { alarm_button: Some(at(RETRY)), continue_button: Some(at(NEXT)), ..Default::default() };
    page.race.finish_rank = Some(2);
    page
}

/// The page behind the button prints the retries of the career, the free one included.
fn prompt(used: u8, free: bool) -> ObservedControls {
    ObservedControls {
        alarm_button: Some(at(ACCEPT)), continue_button: Some(at(GIVE_UP)),
        alarm: AlarmControls { free_daily_available: free, used_in_run: Some(used), ..Default::default() },
        ..Default::default()
    }
}

fn goal_lobby(turn: u16) -> ObservedControls {
    let mut today = race_lobby(turn);
    today.goal_race = true;
    today.hud_turn.as_mut().unwrap().five_status = [Some(200); 5];
    today
}

impl Walk {
    /// Goes to the goal race of this turn and registers it.
    fn race(&mut self, turn: u16, grade: Grade) {
        self.id += 10;
        assert_eq!(self.show(CultivationLobby, goal_lobby(turn)), Some(at(5)), "{turn}");
        self.svc.runtime.lock().unwrap().vision_tracker.uma_id = Some(101601);
        let mut list = race_list(true, true);
        list.race_list.as_mut().unwrap().cards[0].grade = Some(grade);
        assert_eq!(self.show(RaceEntry, list), Some(at(6)));
        assert_eq!(self.show(RaceEntry, confirmation()), Some(at(7)));
    }

    /// The race is lost, and a clock is used on the standings.
    fn retry(&mut self, used: u8, free: bool) {
        self.id += 10;
        assert_eq!(self.show(RaceResult, standings()), Some(at(RETRY)), "{used}");
        assert_eq!(self.show(AlarmPrompt, prompt(used, free)), Some(at(ACCEPT)), "{used}");
    }

    fn lost_for_good(&mut self) {
        self.id += 10;
        assert_eq!(self.show(RaceResult, standings()), Some(at(NEXT)));
    }

    /// Clocks of the career and of the race of this turn.
    fn used(&self, turn: u16) -> (Option<u8>, Option<u8>) {
        let rt = self.svc.runtime.lock().unwrap();
        (rt.vision_tracker.verified_alarms_used_in_run(), rt.vision_tracker.verified_alarms_used_for_turn(turn))
    }

    fn open(&self) -> bool {
        self.svc.snapshot().active_consumable.is_some()
    }

    /// The program is closed and started again. The game stays where it is.
    fn restart(self) -> Self {
        let Self { svc, dir, id, .. } = self;
        drop(svc);
        let (svc, dev) = session(cfg(), &dir);
        svc.set_vision_checkpoint_dir(&dir.0);
        Self { svc, dev, id, dir }
    }

    fn file(&self) -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(self.dir.0.join("vision_career_checkpoint.json")).unwrap()).unwrap()
    }
}

#[test]
fn a_lost_tap_on_a_stored_clock_is_sent_once_more_and_counts_once() {
    let mut walk = Walk::new(cfg());
    walk.race(30, G1);
    walk.retry(0, false);
    for _ in 0..20 {
        assert_eq!(walk.show(AlarmPrompt, prompt(0, false)), None);
        assert!(walk.open(), "the server may still answer");
    }
    assert_eq!(walk.show(AlarmPrompt, prompt(0, false)), Some(at(ACCEPT)));
    assert_eq!(walk.used(30), (Some(0), Some(0)));
    walk.paddock();
    assert!(!walk.open());
    assert_eq!(walk.used(30), (Some(1), Some(1)));
}

#[test]
fn a_new_count_on_the_page_is_no_lost_tap() {
    let mut walk = Walk::new(cfg());
    walk.race(30, G1);
    walk.retry(0, false);
    for _ in 0..30 {
        assert_eq!(walk.show(AlarmPrompt, prompt(1, false)), None);
    }
    assert!(!walk.open());
    assert_eq!(walk.used(30), (Some(1), Some(1)));
}

#[test]
fn a_career_opened_again_from_the_title_counts_the_open_clock_as_used() {
    for (free, lobby_turn) in [(false, 30), (true, 30), (false, 31)] {
        let mut walk = Walk::new(cfg());
        walk.race(30, G1);
        walk.retry(0, free);
        let button = ObservedControls { continue_button: Some(at(2)), ..Default::default() };
        walk.show(TitleStart, button.clone());
        walk.id += 10;
        walk.show(Home, button);
        assert!(walk.open());
        walk.id += 10;
        assert_eq!(walk.show(CultivationLobby, goal_lobby(lobby_turn)), Some(at(5)), "{free} {lobby_turn}");
        assert!(!walk.open());
        // The free clock shows in the career's count when the page prints it next.
        let race = u8::from(lobby_turn == 30);
        assert_eq!(walk.used(lobby_turn), (Some(u8::from(!free)), Some(race)));
        // The race of the same turn is no new race.
        walk.race(lobby_turn, G1);
        assert_eq!(walk.used(lobby_turn).1, Some(race));
        walk.retry(1, false);
        walk.paddock();
        if lobby_turn == 30 {
            walk.lost_for_good();
        }
    }
}

#[test]
fn a_clock_the_reopened_career_still_has_can_be_lost_again() {
    let mut walk = Walk::new(cfg());
    walk.race(30, G1);
    walk.retry(0, false);
    walk.race(30, G1);
    assert_eq!(walk.used(30), (Some(1), Some(1)));
    // The game never took the first one and prints 0 again.
    walk.retry(0, false);
    for _ in 0..20 {
        assert_eq!(walk.show(AlarmPrompt, prompt(0, false)), None);
    }
    assert_eq!(walk.show(AlarmPrompt, prompt(0, false)), Some(at(ACCEPT)));
    walk.paddock();
    assert_eq!(walk.used(30), (Some(1), Some(2)));
    walk.lost_for_good();
}

#[test]
fn a_registration_starts_the_count_that_a_pause_made_unknown() {
    let mut walk = Walk::new(cfg());
    let pause = |walk: &Walk| {
        walk.svc.set_run_status(SessionRunStatus::paused("User paused"));
        walk.svc.set_run_status(SessionRunStatus::Running);
    };
    walk.race(30, G1);
    pause(&walk);
    // The player may have used clocks on this race.
    walk.lost_for_good();
    for (turn, used) in [(34, 0), (40, 1)] {
        walk.race(turn, G1);
        walk.retry(used, false);
        walk.paddock();
        pause(&walk);
    }
}

#[test]
fn a_free_clock_is_kept_for_the_races_the_player_chose() {
    for grade in [G2, Maiden, Special] {
        let mut walk = Walk::new(cfg());
        walk.race(30, grade);
        // The career's count is unread, and the page that prints it stays closed.
        assert_eq!(walk.used(30).0, None);
        walk.lost_for_good();
        // A failed goal opens the page by itself.
        let mut walk = Walk::new(cfg());
        walk.race(30, grade);
        assert_eq!(walk.show(AlarmPrompt, prompt(0, true)), Some(at(GIVE_UP)), "{grade:?}");
        assert!(!walk.open());
    }
}

#[test]
fn the_free_clock_counts_for_its_race_but_not_toward_the_stored_ones() {
    let mut walk = Walk::new(cfg());
    walk.race(30, G1);
    for (used, free) in [(0, true), (1, false)] {
        walk.retry(used, free);
        walk.paddock();
    }
    assert_eq!(walk.used(30), (Some(2), Some(2)));
    walk.lost_for_good();
    // One stored clock is gone, so two are left, also after a restart.
    walk.race(34, G1);
    walk.retry(2, false);
    walk.paddock();
    let mut walk = walk.restart();
    walk.race(40, G1);
    walk.retry(3, false);
    walk.paddock();
    walk.lost_for_good();
    // A page that opens by itself is left as well.
    assert_eq!(walk.show(AlarmPrompt, prompt(4, false)), Some(at(GIVE_UP)));
}

#[test]
fn a_start_on_a_page_without_a_date_goes_on_without_a_clock() {
    for free in [false, true] {
        let mut walk = Walk::new(cfg());
        walk.lost_for_good();
        let mut walk = Walk::new(cfg());
        assert_eq!(walk.show(AlarmPrompt, prompt(0, free)), Some(at(GIVE_UP)));
    }
}

#[test]
fn a_page_with_nothing_to_use_is_left_and_never_paid() {
    let no_button = |used| ObservedControls { alarm_button: None, ..prompt(used, false) };
    let mut buy = no_button(1);
    buy.continue_button = None;
    buy.alarm.purchase_prompt = true;
    buy.alarm.cancel_button = Some(at(11));
    for (page, leaves) in [(no_button(5), GIVE_UP), (no_button(1), GIVE_UP), (prompt(5, false), GIVE_UP), (buy, 11)] {
        let mut limits = cfg();
        // More than the game allows.
        limits.races.max_alarms_per_run = 9;
        let mut walk = Walk::new(limits);
        walk.race(30, G1);
        assert_eq!(walk.show(RaceResult, standings()), Some(at(RETRY)));
        assert_eq!(walk.show(AlarmPrompt, page), Some(at(leaves)));
        assert!(!walk.open());
        walk.lost_for_good();
    }
}

#[test]
fn a_restarted_program_still_knows_the_race_it_entered() {
    let dated = || ObservedControls { hud_turn: goal_lobby(30).hud_turn, ..Default::default() };
    let mut walk = Walk::new(cfg());
    walk.race(30, G1);
    walk.retry(0, false);
    walk.paddock();
    assert_eq!(walk.file()["entered_race"], serde_json::json!([900_030, "G1"]));
    let mut walk = walk.restart();
    walk.show(RaceEntry, dated());
    assert_eq!(walk.used(30), (Some(1), Some(1)));
    walk.retry(1, false);
    walk.paddock();
    walk.lost_for_good();

    // The lobby offers the turn again, so no race is entered.
    assert_eq!(walk.show(CultivationLobby, goal_lobby(30)), Some(at(5)));
    assert!(walk.file().get("entered_race").is_none());
}

#[test]
fn a_file_of_the_release_before_loads_without_the_race() {
    let mut walk = Walk::new(cfg());
    walk.race(30, G1);
    walk.retry(0, false);
    walk.paddock();
    let mut old = walk.file();
    old.as_object_mut().unwrap().remove("entered_race");
    old["alarm_race"] = serde_json::json!({"turn": 30, "used": 1, "run_before_race": 0});
    let path = walk.dir.0.join("vision_career_checkpoint.json");
    let Walk { svc, dir, id, dev } = walk;
    drop(svc);
    std::fs::write(&path, old.to_string()).unwrap();
    let mut walk = Walk { svc: EngineService::new(cfg()), dir, id, dev }.restart();
    walk.show(RaceEntry, ObservedControls { hud_turn: goal_lobby(30).hud_turn, ..Default::default() });
    assert_eq!(walk.svc.runtime.lock().unwrap().vision_tracker.uma_id, Some(101601));
    assert_eq!(walk.used(30), (Some(1), Some(1)));
    walk.lost_for_good();
}
