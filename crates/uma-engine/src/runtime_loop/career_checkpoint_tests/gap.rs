//! The record of a career whose turns were not all seen.
use super::*;

#[test]
fn old_and_unrecognized_luck_gaps_leave_the_career_loadable() {
    use crate::career_report::LuckGap;
    let dir = Temp::new();
    save(&dir, 4);
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(dir.file()).unwrap()).unwrap();
    json["log"]["luck"] = serde_json::json!([
        {"turn":1, "total":0, "joined":false},
        {"turn":2, "total":15, "joined":true},
        {"turn":3, "total":15, "joined":false, "gap":"future_code"},
        {"turn":4, "total":15, "joined":false, "gap":"preview_missing", "projected_score":24500}
    ]);
    fs::write(dir.file(), serde_json::to_vec(&json).unwrap()).unwrap();
    let e = dir.engine();
    feed(&e, SceneId::CultivationLobby, None, hud(4));
    let points = e.snapshot().career.luck;
    assert_eq!(points.len(), 4);
    assert_eq!(points[1].total, 15);
    assert_eq!(points[0].gap, None);
    assert_eq!(points[2].gap, Some(LuckGap::Unknown));
    assert_eq!(points[3].gap, Some(LuckGap::PreviewMissing));
    assert_eq!(points[2].projected_score, None);
    assert_eq!(points[3].projected_score, Some(24500));
    assert!(!points[3].joined);
}

/// Two turns were played while the program was closed. One look at the formation page is due, and
/// the sport levels tell a second career with the same trainee and the same deck.
#[test]
fn a_career_that_went_on_unseen_keeps_its_record_until_a_page_speaks_against_it() {
    let overview = |first| {
        let mut sport_levels = [Some(9); 15];
        sport_levels[0] = Some(first);
        ObservedControls { uaf: crate::UafObservation {
            overview: Some(uma_vision::UafSportOverviewObservation {
                visible: true, sport_levels, color_totals: [36 + u16::from(first), 45, 45].map(Some), ..Default::default()
            }), ..Default::default()
        }, ..Default::default() }
    };
    let formation = |first| {
        let mut page = prep();
        page.prep_confirm_aptitudes = None;
        page.formation_summary = true;
        page.deck_slots.as_mut().unwrap()[0].card_id = Some(first);
        page
    };
    let factors = Some([3, 1, 4, 2, 0]);
    for (first_card, first_level, restart, kept) in [
        (IDS[0], 9, false, true), (IDS[0], 1, false, true), (IDS[0], 0, false, false),
        (30110, 9, false, false), (IDS[0], 9, true, true), (IDS[0], 0, true, false),
    ] {
        let dir = Temp::new();
        let e = dir.engine();
        feed(&e, SceneId::PrepConfirm, None, prep());
        feed(&e, SceneId::CultivationLobby, None, hud(31));
        e.runtime.lock().unwrap().vision_tracker.zhong_ma_blue = factors;
        feed(&e, SceneId::CultivationLobby, None, hud(31));
        let level = if first_level == 0 { 5 } else { 1 };
        e.runtime.lock().unwrap().vision_tracker.uaf.history.sport_levels[0] = Some(level);
        feed(&e, SceneId::CultivationLobby, None, hud(31));
        drop(e);
        let e = dir.engine();
        // The numbers grew by more than any limit that could be named.
        let mut later = hud(35);
        later.hud_turn.as_mut().unwrap().five_status = [Some(700); 5];
        feed(&e, SceneId::CultivationLobby, None, later.clone());
        let state = |e: &EngineService| {
            let rt = e.runtime.lock().unwrap();
            (rt.vision_tracker.zhong_ma_blue, rt.vision_tracker.uaf.career_doubted)
        };
        assert_eq!(state(&e), (factors, true));
        let saved = || serde_json::from_slice::<serde_json::Value>(&fs::read(dir.file()).unwrap()).unwrap()["last_turn"].clone();
        assert_eq!(saved(), 31, "a doubted record is not carried on");
        feed(&e, SceneId::SystemModal, None, formation(first_card));
        let e = if restart {
            // The deck has been seen, the sport levels have not.
            feed(&e, SceneId::CultivationLobby, None, later.clone());
            drop(e);
            let again = dir.engine();
            feed(&again, SceneId::CultivationLobby, None, later.clone());
            again
        } else { e };
        feed(&e, SceneId::UafSportOverview, None, overview(first_level.max(1)));
        assert_eq!(state(&e).0, factors.filter(|_| kept), "{first_card} {first_level} {restart}");
        if kept {
            assert!(!state(&e).1);
            feed(&e, SceneId::CultivationLobby, None, later);
            assert_eq!(saved(), 35);
            assert!(e.runtime.lock().unwrap().vision_tracker.uaf.levels_before_gap.is_none());
        }
    }
}

/// The first picture after a restart can be the formation modal, before any dated HUD.
#[test]
fn the_live_formation_precedes_a_saved_deck_for_the_same_trainee() {
    for first in [IDS[0], 30188, 10104] {
        let dir = Temp::new();
        save(&dir, 3);
        let e = dir.engine();
        let mut live = prep();
        live.formation_summary = true;
        live.prep_confirm_aptitudes = None;
        live.deck_slots.as_mut().unwrap()[0].card_id = Some(first);
        feed(&e, SceneId::SystemModal, None, live);
        feed(&e, SceneId::CultivationLobby, None, hud(3));
        let rt = e.runtime.lock().unwrap();
        let tracker = &rt.vision_tracker;
        assert!(tracker.uaf.deck_seen);
        assert_eq!(tracker.deck_slots[0].as_ref().unwrap().card_id, Some(first));
        assert_eq!(tracker.card_bonds[8], (first == IDS[0]).then_some(8));
        assert_eq!(tracker.card_bonds[0], (first == IDS[0]).then_some(24));
    }
}

/// One picture in the middle of a career was taken for a setup page.
#[test]
fn a_setup_page_puts_the_record_aside_and_the_next_turn_page_decides() {
    let dir = Temp::new();
    save(&dir, 12);
    let e = dir.engine();
    feed(&e, SceneId::CultivationLobby, None, hud(12));
    let known = || e.runtime.lock().unwrap().vision_tracker.card_bonds[0];
    assert_eq!(known(), Some(24));
    feed(&e, SceneId::PrepDeck, None, Default::default());
    assert_eq!(known(), None);
    feed(&e, SceneId::CultivationLobby, None, hud(12));
    assert_eq!(known(), Some(24));
    // A real setup leads to turn 1, even when the last career ended there.
    for turn in [12, 1] {
        save(&dir, turn);
        let e = dir.engine();
        feed(&e, SceneId::PrepConfirm, None, prep());
        feed(&e, SceneId::CultivationLobby, None, hud(1));
        assert_eq!(e.runtime.lock().unwrap().vision_tracker.card_bonds[..], [None, None, None, None, None, None, Some(0), Some(0), None]);
    }
}

/// A training at 58, two race days when the numbers are obscured, and the
/// first summer-camp turn. Closing the program during a fade must not
/// lose the earlier tournaments or sign off on the unobserved turns.
#[test]
fn a_restart_between_race_days_keeps_only_the_confirmed_history() {
    let dir = Temp::new();
    let e = dir.engine();
    let mut deck = prep();
    deck.deck_slots.as_mut().unwrap()[0].card_id = Some(30188);
    let blue = [3, 6, 3, 0, 0];
    feed(&e, SceneId::PrepLegacy, None, ObservedControls { prep_legacy_blue: Some(blue), ..Default::default() });
    feed(&e, SceneId::PrepConfirm, None, deck.clone());
    feed(&e, SceneId::CultivationLobby, None, hud(1));
    feed(&e, SceneId::Training, None, hud(58));
    {
        let mut rt = e.runtime.lock().unwrap();
        let v = &mut rt.vision_tracker;
        v.card_bonds[0] = Some(100);
        let h = &mut v.uaf.history;
        h.friend_stage = Some(2);
        h.friend_outings_used = Some(5);
        h.win_history[..3].fill([[Some(true); 5]; 3]);
        h.win_history[1][1][0] = Some(false);
    }
    feed(&e, SceneId::Training, None, hud(58));
    let saved = fs::read(dir.file()).unwrap();
    let blank = |turn| {
        let mut page = hud(turn);
        page.hud_turn.as_mut().unwrap().five_status = [None; 5];
        page
    };
    feed(&e, SceneId::CultivationLobby, None, blank(59));
    drop(e);
    let e = dir.engine();
    feed(&e, SceneId::CultivationLobby, None, blank(60));
    assert_eq!(fs::read(dir.file()).unwrap(), saved);
    feed(&e, SceneId::CultivationLobby, None, hud(61));
    assert!(e.runtime.lock().unwrap().vision_tracker.uaf.career_doubted);
    assert_eq!(fs::read(dir.file()).unwrap(), saved);
    deck.formation_summary = true;
    feed(&e, SceneId::SystemModal, None, deck);
    let mut overview = ObservedControls::default();
    overview.uaf.overview = Some(uma_vision::UafSportOverviewObservation {
        visible: true, sport_levels: [Some(40); 15], color_totals: [Some(200); 3], ..Default::default()
    });
    feed(&e, SceneId::UafSportOverview, None, overview);
    feed(&e, SceneId::Training, None, hud(62));
    drop(e);
    let e = dir.engine();
    feed(&e, SceneId::Training, None, hud(62));
    let report = e.export_diagnostics();
    assert_eq!(report["career"]["first_check"]["saved_turn"], 62);
    let rt = e.runtime.lock().unwrap();
    let v = &rt.vision_tracker;
    assert!(v.started_from_turn1 && !v.uaf.career_doubted);
    assert_eq!(v.zhong_ma_blue, Some(blue));
    let h = &v.uaf.history;
    assert_eq!((h.friend_stage, h.friend_outings_used), (Some(2), Some(5)));
    assert_eq!(h.comp_color_wins(62), [Some([5; 3]), Some([5, 4, 5]), Some([5; 3]), Some([5; 3]), None]);
    assert!(h.pending_action.is_none());
    assert_eq!(h.raced(58), None);
    assert_eq!(h.raced(59), None);
}

/// A current formation can be visible before the date that identifies a gap.
/// A renewed request to check the deck must be actionable by automatic play.
#[test]
fn a_gap_after_the_formation_still_opens_the_menu_and_resumes_saving() {
    let dir = Temp::new();
    save(&dir, 31);
    let e = dir.engine();
    e.attach_device(Arc::new(resume::Accepting), &dir.0.join("ledger.jsonl")).unwrap();
    let formation = ObservedControls { formation_summary: true, prep_confirm_aptitudes: None, ..prep() };
    feed(&e, SceneId::SystemModal, None, formation.clone());
    e.try_set_run_status(crate::SessionRunStatus::Running).unwrap();
    let lobby = ObservedControls { career_menu_button: Some((80, 140)), ..hud(35) };
    feed(&e, SceneId::CultivationLobby, None, lobby.clone());
    assert_eq!(resume::tap_at(&e), Some((80, 140)));
    let menu = ObservedControls { career_menu_formation: Some((24, 76)), ..Default::default() };
    feed(&e, SceneId::SystemModal, None, menu);
    assert_eq!(resume::tap_at(&e), Some((24, 76)));
    feed(&e, SceneId::SystemModal, None, formation);
    feed(&e, SceneId::CultivationLobby, None, lobby);
    let rt = e.runtime.lock().unwrap();
    let v = &rt.vision_tracker;
    assert!(v.started_from_turn1 && v.uaf.deck_seen && !v.uaf.career_doubted);
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(dir.file()).unwrap()).unwrap();
    assert_eq!(saved["last_turn"], 35);
}
