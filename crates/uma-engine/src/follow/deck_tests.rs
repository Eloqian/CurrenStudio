//! The deck on record against the deck that is played.
use super::*;
use uma_core::{ScenarioKind, SourceEpoch};
use uma_vision::{CardSignature, CardSignatureIndex, ObservedDeckSlot, ObservedPartner, ObservedTileDetail, VisionTurnObservation};

/// Friend, stamina, two speed, power and wit cards.
const DECK: [u32; 6] = [30188, 30110, 30178, 30154, 30183, 30179];
const EPOCH: SourceEpoch = SourceEpoch(1);

fn cards(ids: [Option<u32>; 6]) -> ObservedControls {
    ObservedControls {
        deck_slots: Some(std::array::from_fn(|slot| ObservedDeckSlot {
            slot, card_id: ids[slot], limit_break: Some(4), live_vector: Some(axis(ids[slot].map_or(0, |id| id as usize % 700))),
        })),
        ..Default::default()
    }
}

fn formation(ids: [u32; 6]) -> ObservedControls {
    ObservedControls { formation_summary: true, observed_uma_id: Some(101601), ..cards(ids.map(Some)) }
}

fn lobby(turn: u16) -> ObservedControls {
    ObservedControls {
        hud_turn: Some(VisionTurnObservation { turn: Some(turn), vital_pct: Some(80.0), ..Default::default() }),
        ..Default::default()
    }
}

fn axis(i: usize) -> Vec<f32> {
    let mut v = vec![0.0; 768];
    v[i] = 1.0;
    v
}

/// The deck, the two staff, an outsider and Ryoka's training-page portrait.
const OUTSIDER: u32 = 30028;
fn runtime() -> RuntimeController {
    let mut rt = RuntimeController::from_config(&AppConfig::default());
    rt.card_db = Some(crate::runtime_tests::data_with_effectless_card().cards);
    let entries = DECK.into_iter().chain([102, 103, OUTSIDER, 104]).enumerate()
        .map(|(i, id)| CardSignature { id, vector: axis(i) })
        .chain([CardSignature { id: 30188, vector: axis(9) }]).collect();
    rt.partner_index = Some(Arc::new(CardSignatureIndex { version: 1, side: 16, white_mask: false, entries }));
    rt.follow = Some(Default::default());
    rt
}

fn show(rt: &mut RuntimeController, scene: SceneId, controls: &ObservedControls) -> String {
    rt.check_career_scope(scene, controls);
    let turn = controls.hud_turn.as_ref().and_then(|h| h.turn);
    let run = rt.vision_tracker.resolve_run_id(EPOCH, ScenarioKind::Uaf, scene, turn);
    rt.vision_tracker.observe_frame("test", EPOCH, &run, ScenarioKind::Uaf, scene, controls);
    collect_training(rt, scene, controls);
    run
}

fn ids(rt: &RuntimeController) -> [Option<u32>; 6] {
    rt.vision_tracker.deck_slots.each_ref().map(|s| s.as_ref()?.card_id)
}

fn training(turn: u16, slot: usize, people: &[(usize, Option<u8>, u8)]) -> ObservedControls {
    ObservedControls {
        selected_training: Some(slot as i32),
        restriction: Some(uma_brain::TrainingRestriction::Unrestricted),
        selected_tile_detail: Some(ObservedTileDetail {
            slot, stat_gains: [Some(4); 5], skill_pt_gain: Some(3), fail_rate: Some(0), vital_delta_pct: Some(-10.0),
            partners: people.iter().map(|&(picture, card_type, bond)| ObservedPartner {
                occupied: true, card_type, bond_pct: Some(bond), portrait_vector: Some(axis(picture)), ..Default::default()
            }).collect(),
            ..Default::default()
        }),
        ..lobby(turn)
    }
}

fn wants_the_deck(rt: &RuntimeController) -> bool {
    let mut needs = crate::vision_uaf_reading::ReadingNeeds::default();
    needs.formation(&rt.vision_tracker, rt.card_db.as_ref());
    needs.items.iter().any(|m| matches!(m.code.as_str(), "deck_overview" | "career_changed") && m.blocking)
}

/// 26 December, 01:31:12: the deck page showed through the closing confirm page, too pale to
/// name the fourth card, and the career began without it.
#[test]
fn a_card_that_fades_with_the_page_is_not_forgotten() {
    let mut rt = runtime();
    show(&mut rt, SceneId::PrepConfirm, &cards(DECK.map(Some)));
    let mut pale = cards(DECK.map(Some));
    let slot = &mut pale.deck_slots.as_mut().unwrap()[3];
    slot.card_id = None;
    slot.live_vector.as_mut().unwrap()[701] = 1.1;
    show(&mut rt, SceneId::PrepDeck, &pale);
    assert_eq!(ids(&rt), DECK.map(Some));
}

#[test]
fn a_card_swapped_on_the_deck_page_is_not_passed_off_as_the_one_before() {
    let mut rt = runtime();
    show(&mut rt, SceneId::PrepDeck, &cards(DECK.map(Some)));
    assert_eq!(ids(&rt), DECK.map(Some));
    // The new cards are in place, and one of them cannot be named.
    let mut swapped = DECK.map(Some);
    (swapped[1], swapped[5]) = (Some(OUTSIDER), None);
    show(&mut rt, SceneId::PrepDeck, &cards(swapped));
    assert_eq!(ids(&rt), swapped);
    // The last page before the start can add to it, and an unread row there takes nothing away.
    show(&mut rt, SceneId::PrepConfirm, &cards([None, None, None, None, None, Some(30137)]));
    swapped[5] = Some(30137);
    show(&mut rt, SceneId::PrepConfirm, &cards([None; 6]));
    assert_eq!(ids(&rt), swapped);
}

#[test]
fn a_formation_page_with_another_deck_ends_the_career_on_record() {
    let mut rt = runtime();
    show(&mut rt, SceneId::SystemModal, &formation(DECK));
    let run = show(&mut rt, SceneId::CultivationLobby, &lobby(20));
    rt.vision_tracker.zhong_ma_blue = Some([9; 5]);
    rt.vision_tracker.card_bonds = [Some(80); 9];
    assert_eq!(show(&mut rt, SceneId::SystemModal, &formation(DECK)), run);
    assert_eq!(rt.vision_tracker.zhong_ma_blue, Some([9; 5]));
    let mut other = DECK;
    other[2] = OUTSIDER;
    assert_ne!(show(&mut rt, SceneId::SystemModal, &formation(other)), run);
    assert_eq!(ids(&rt), other.map(Some));
    assert_eq!((rt.vision_tracker.zhong_ma_blue, rt.vision_tracker.card_bonds), (None, [None; 9]));
}

#[test]
fn a_stranger_on_a_training_or_in_an_event_asks_for_the_formation_page() {
    let known = || {
        let mut rt = runtime();
        show(&mut rt, SceneId::SystemModal, &formation(DECK));
        show(&mut rt, SceneId::CultivationLobby, &lobby(20));
        // As after a restart, or when following is switched on again.
        rt.vision_tracker.uaf.deck_seen = false;
        rt
    };
    let look = |rt: &mut RuntimeController, person| for _ in 0..2 {
        show(rt, SceneId::Training, &training(20, 0, &[(0, Some(5), 30), person]));
    };
    // The reporter wears no badge, but her background can look like one.
    for person in [(2, Some(0), 40), (7, Some(2), 40)] {
        let mut rt = known();
        look(&mut rt, person);
        assert!(!wants_the_deck(&rt), "{person:?}");
    }
    // The portrait of the friend card with the badge of a guts card: another card of hers.
    let mut rt = known();
    look(&mut rt, (0, Some(3), 40));
    assert!(wants_the_deck(&rt));
    let mut rt = known();
    look(&mut rt, (8, Some(0), 40));
    assert!(wants_the_deck(&rt));
    // Nothing that was judged by the deck on record is reported.
    rt.vision_tracker.uaf.history.consultations_remaining = Some(2);
    let status = status(&mut rt, SceneId::Training, &training(20, 0, &[(0, Some(5), 30)]));
    assert_eq!(status.missing.iter().map(|m| m.code.as_str()).collect::<Vec<_>>(), ["career_changed"]);
    assert_eq!((status.advice, status.next.map(|step| step.code)), (None, Some("back_to_lobby".into())));
    show(&mut rt, SceneId::SystemModal, &formation(DECK));
    assert!(!wants_the_deck(&rt));
    look(&mut rt, (8, Some(0), 40));
    assert!(!wants_the_deck(&rt), "the page itself has shown the deck");
    // A card that the page cannot name is the open question then, not the one on record.
    let mut rt = known();
    look(&mut rt, (8, Some(0), 40));
    let mut page = formation(DECK);
    let other = &mut page.deck_slots.as_mut().unwrap()[4];
    (other.card_id, other.live_vector) = (None, Some(axis(702)));
    show(&mut rt, SceneId::SystemModal, &page);
    assert_eq!((wants_the_deck(&rt), ids(&rt)[3], ids(&rt)[4]), (false, Some(DECK[3]), None));

    for (trainee, doubted) in [(None, false), (Some(101601), false), (Some(100101), true)] {
        let mut rt = known();
        show(&mut rt, SceneId::EventChoice, &ObservedControls { event_trainee: trainee, ..Default::default() });
        assert_eq!(wants_the_deck(&rt), doubted, "{trainee:?}");
        // The page shows the same cards and does not tell the trainee.
        rt.vision_tracker.zhong_ma_blue = Some([9; 5]);
        show(&mut rt, SceneId::SystemModal, &ObservedControls { observed_uma_id: None, ..formation(DECK) });
        assert!(!wants_the_deck(&rt));
        assert_eq!(rt.vision_tracker.uma_id, (!doubted).then_some(101601));
        assert_eq!(rt.vision_tracker.zhong_ma_blue.is_some(), !doubted, "what was read of the career before is gone");
    }
}

#[test]
fn trainings_seen_before_the_formation_page_do_not_have_to_be_opened_again() {
    let mut rt = runtime();
    show(&mut rt, SceneId::CultivationLobby, &lobby(20));
    show(&mut rt, SceneId::Training, &training(20, 0, &[(2, Some(0), 40), (3, Some(0), 60), (6, None, 20)]));
    let people = |rt: &RuntimeController| rt.vision_tracker.bundle.as_ref().unwrap().tiles[0].as_ref().unwrap()
        .partners.iter().map(|p| (p.deck_slot, p.npc_slot)).collect::<Vec<_>>();
    assert_eq!(people(&rt), [(None, None), (None, None), (None, Some(0))]);
    let menu = ObservedControls { career_menu_formation: Some((24, 76)), ..Default::default() };
    let checking = status(&mut rt, SceneId::SystemModal, &menu);
    assert_eq!((checking.phase, checking.next), (FollowPhase::Collecting, advice::step("open_formation", None)));
    show(&mut rt, SceneId::SystemModal, &formation(DECK));
    assert!(status(&mut rt, SceneId::SystemModal, &menu).next.is_none());
    assert_eq!(people(&rt), [(Some(2), None), (Some(3), None), (None, Some(0))]);
    assert_eq!(rt.vision_tracker.card_bonds, [None, None, Some(40), Some(60), None, None, Some(20), None, None]);
}

#[test]
fn the_deck_decides_whether_ryoka_is_a_card_when_following_or_changing_careers() {
    let mut other = DECK;
    other[0] = OUTSIDER;
    let mut rt = runtime();
    show(&mut rt, SceneId::CultivationLobby, &lobby(2));
    let picture = training(2, 2, &[(9, Some(0), 8)]);
    show(&mut rt, SceneId::Training, &picture);
    assert_eq!(rt.vision_tracker.card_bonds[8], None);
    show(&mut rt, SceneId::SystemModal, &formation(other));
    let who = |rt: &RuntimeController| {
        let person = &rt.vision_tracker.bundle.as_ref().unwrap().tiles[2].as_ref().unwrap().partners[0];
        (person.deck_slot, person.npc_slot)
    };
    assert_eq!(who(&rt), (None, Some(2)));
    assert_eq!(rt.vision_tracker.card_bonds[8], Some(8));
    rt.vision_tracker.uaf.deck_seen = false;
    for _ in 0..2 {
        show(&mut rt, SceneId::Training, &picture);
    }
    assert!(!wants_the_deck(&rt));

    for (deck, person, expected, bond) in [
        (DECK, (0, Some(5), 45), (Some(0), None), (Some(45), None)),
        (other, (9, None, 0), (None, Some(2)), (None, Some(0))),
    ] {
        show(&mut rt, SceneId::SystemModal, &formation(deck));
        assert_eq!(rt.vision_tracker.card_bonds, [None; 9]);
        assert!(rt.vision_tracker.partner_vectors.iter().all(Option::is_none));
        show(&mut rt, SceneId::CultivationLobby, &lobby(2));
        show(&mut rt, SceneId::Training, &training(2, 2, &[person]));
        assert_eq!(who(&rt), expected);
        assert_eq!((rt.vision_tracker.card_bonds[0], rt.vision_tracker.card_bonds[8]), bond);
    }
}

#[test]
fn a_ryoka_role_that_conflicts_with_a_restored_deck_must_not_change_any_bond() {
    let mut other = DECK;
    other[0] = OUTSIDER;
    for (old, badge, bare, conflict) in [
        (other, Some(5), false, true), (DECK, None, true, true),
        (other, None, false, false), (DECK, None, false, false),
        (other, Some(0), false, false), (DECK, Some(2), false, false),
    ] {
        let mut rt = runtime();
        show(&mut rt, SceneId::SystemModal, &formation(old));
        show(&mut rt, SceneId::CultivationLobby, &lobby(2));
        rt.vision_tracker.uaf.deck_seen = false;
        let before = rt.vision_tracker.card_bonds;
        let mut preview = training(2, 2, &[(9, badge, 8)]);
        preview.selected_tile_detail.as_mut().unwrap().partners[0].uncovered_rim = bare;
        for _ in 0..3 {
            show(&mut rt, SceneId::Training, &preview);
        }
        assert_eq!(wants_the_deck(&rt), conflict, "unconfirmed deck {old:?}, badge {badge:?}");
        assert_eq!(rt.vision_tracker.card_bonds, before);
        // If the page confirms the old deck, the misleading badge no longer holds it up.
        show(&mut rt, SceneId::SystemModal, &formation(old));
        assert!(!wants_the_deck(&rt));
        assert_eq!(rt.vision_tracker.card_bonds[if old == DECK { 0 } else { 8 }], Some(8));
    }
}

#[test]
fn automatic_training_can_complete_a_preview_read_before_the_deck_in_follow_mode() {
    let mut rt = runtime();
    show(&mut rt, SceneId::CultivationLobby, &lobby(2));
    show(&mut rt, SceneId::Training, &training(2, 2, &[(9, None, 8)]));
    assert_eq!(rt.vision_tracker.card_bonds[8], None);
    rt.follow = None;
    let mut deck = DECK;
    deck[0] = OUTSIDER;
    show(&mut rt, SceneId::SystemModal, &formation(deck));
    assert_eq!(rt.vision_tracker.card_bonds[8], Some(8));
    let b = rt.vision_tracker.bundle.as_ref().unwrap();
    assert_eq!(b.tiles[2].as_ref().unwrap().partners[0].npc_slot, Some(2));
}

fn status(rt: &mut RuntimeController, scene: SceneId, controls: &ObservedControls) -> FollowStatus {
    let run = show(rt, scene, controls);
    let mut p = crate::runtime_tests::proposal(&run);
    (p.scenario, p.max_turn, p.turn, p.source_epoch) = (ScenarioKind::Uaf, 78, rt.vision_tracker.bundle.as_ref().unwrap().turn, EPOCH);
    let game = crate::StateCommitter::new("test", uma_core::StateSource::Vision).commit(p).unwrap();
    let mut follow = rt.follow.take().unwrap();
    let reading = follow.observe(rt, &game, scene, controls, &AppConfig::default(), None);
    rt.follow = Some(follow);
    reading.status
}

fn asks_for_her_stage(status: &FollowStatus) -> bool {
    status.missing.iter().any(|m| m.code == "friend_stage" && m.blocking)
}

fn badged_lobby(badge: bool) -> ObservedControls {
    let mut controls = lobby(20);
    controls.uaf.lobby = Some(uma_vision::UafLobbyObservation { friend_badge: Some(badge), ..Default::default() });
    controls
}

/// Joined at turn 20. Her bond is only seen while she stands on a training, and settles her stage.
#[test]
fn the_stage_of_the_scenario_friend_read_once_counts_on_the_next_turn() {
    let mut rt = runtime();
    show(&mut rt, SceneId::SystemModal, &formation(DECK));
    assert!(asks_for_her_stage(&status(&mut rt, SceneId::CultivationLobby, &badged_lobby(false))));
    status(&mut rt, SceneId::Training, &training(20, 0, &[(0, Some(5), 30)]));
    assert!(!asks_for_her_stage(&status(&mut rt, SceneId::CultivationLobby, &badged_lobby(false))));
    assert!(rt.vision_tracker.uaf.history.friend_stage.is_some());
}

/// T2, before debut. No outing badge and no fresh reading of the friend.
#[test]
fn missing_first_encounter_needs_a_bond_not_an_outing() {
    let mut rt = runtime();
    show(&mut rt, SceneId::SystemModal, &formation(DECK));
    let mut page = lobby(2);
    page.uaf.lobby = Some(uma_vision::UafLobbyObservation {
        friend_badge: Some(false), color_totals: [5, 5, 15].map(Some), ..Default::default()
    });
    show(&mut rt, SceneId::CultivationLobby, &page);
    let h = &mut rt.vision_tracker.uaf.history;
    h.friend_outings_used = Some(0);
    h.friend_stage = None;
    h.doubt.bond = Some(25);
    rt.vision_tracker.card_bonds[0] = None;
    let waiting = status(&mut rt, SceneId::CultivationLobby, &page);
    assert!(waiting.missing.iter().any(|m| m.blocking && m.code == "friend_encounter"));
    assert!(!asks_for_her_stage(&waiting));
    assert_eq!(rt.vision_tracker.uaf.history.friend_stage, None, "the old bond is not evidence");
    let single = FollowStatus {
        missing: waiting.missing.into_iter().filter(|m| m.code == "friend_encounter").collect(),
        ..Default::default()
    };
    for scene in [SceneId::Training, SceneId::CultivationLobby] {
        assert_eq!(advice::next_step(scene, &page, &single, [1; 5], &rt.vision_tracker), None);
    }
    status(&mut rt, SceneId::Training, &training(2, 0, &[(0, Some(5), 35)]));
    let ready = status(&mut rt, SceneId::CultivationLobby, &page);
    assert!(!ready.missing.iter().any(|m| m.code.starts_with("friend_")));
    assert_eq!(rt.vision_tracker.uaf.history.friend_stage, Some(1));
}

/// Joined after her outings began. The panel sends the player to the list, so the list has to answer.
#[test]
fn the_outing_list_the_player_opens_settles_how_far_the_friend_is() {
    let mut rt = runtime();
    show(&mut rt, SceneId::SystemModal, &formation(DECK));
    assert!(asks_for_her_stage(&status(&mut rt, SceneId::CultivationLobby, &badged_lobby(true))));
    let list = ObservedControls {
        outing: uma_vision::ObservedOutingModal { friend_done: Some(2), ..Default::default() }, ..Default::default()
    };
    show(&mut rt, SceneId::Outing, &list);
    assert!(!asks_for_her_stage(&status(&mut rt, SceneId::CultivationLobby, &badged_lobby(true))));
    assert_eq!(rt.vision_tracker.uaf.history.friend_outings_used, Some(2));
}

/// The group can go out and she cannot yet, so the badge alone says nothing about her.
#[test]
fn a_badge_shared_with_a_group_is_looked_up_once_a_turn() {
    let mut rt = runtime();
    let mut deck = DECK;
    deck[1] = 30137;
    show(&mut rt, SceneId::SystemModal, &formation(deck));
    show(&mut rt, SceneId::CultivationLobby, &badged_lobby(true));
    let history = &mut rt.vision_tracker.uaf.history;
    (history.friend_stage, history.friend_outings_used) = (Some(1), Some(0));
    assert!(asks_for_her_stage(&status(&mut rt, SceneId::CultivationLobby, &badged_lobby(true))));
    let peek = |rt: &mut RuntimeController| {
        let mut lobby = badged_lobby(true);
        lobby.turn_options = vec![crate::flow::TurnOption { train: 8, target: (5, 6), visual_score: None, consumes: None }];
        rt.vision_tracker.drive_outing_peek(SceneId::CultivationLobby, &lobby, rt.card_db.as_ref(), 0).is_some()
    };
    assert!(peek(&mut rt));
    let list = ObservedControls {
        outing: uma_vision::ObservedOutingModal { buttons: vec![(0, (1, 2)), (1, (3, 4))], friend_listed: Some(false), ..Default::default() }, ..Default::default()
    };
    show(&mut rt, SceneId::Outing, &list);
    assert!(!asks_for_her_stage(&status(&mut rt, SceneId::CultivationLobby, &badged_lobby(true))) && !peek(&mut rt));
    // She may have joined by the next turn.
    let mut next = badged_lobby(true);
    next.hud_turn = lobby(21).hud_turn;
    show(&mut rt, SceneId::CultivationLobby, &next);
    assert!(!rt.vision_tracker.uaf.history.friend_unlisted && peek(&mut rt));
}

/// The list is there, but a name on it was not read. It may be hers.
#[test]
fn an_outing_list_with_an_unread_name_does_not_say_that_she_stays_home() {
    let mut rt = runtime();
    let mut deck = DECK;
    deck[1] = 30137;
    show(&mut rt, SceneId::SystemModal, &formation(deck));
    show(&mut rt, SceneId::CultivationLobby, &badged_lobby(true));
    let history = &mut rt.vision_tracker.uaf.history;
    (history.friend_stage, history.friend_outings_used) = (Some(1), Some(0));
    let list = |listed| ObservedControls {
        outing: uma_vision::ObservedOutingModal { buttons: vec![(0, (1, 2)), (1, (3, 4))], friend_listed: listed, ..Default::default() },
        ..Default::default()
    };
    // What another picture of the same list has shown stays known.
    for (listed, asks) in [(None, true), (Some(false), false), (None, false)] {
        show(&mut rt, SceneId::Outing, &list(listed));
        assert_eq!(asks_for_her_stage(&status(&mut rt, SceneId::CultivationLobby, &badged_lobby(true))), asks, "{listed:?}");
    }
}

/// Two pictures in a row can catch the jumping mark over the same bond, or the pulse of the bar.
#[test]
fn a_value_hidden_twice_is_still_read_while_the_training_stays_selected() {
    let mut rt = runtime();
    show(&mut rt, SceneId::SystemModal, &formation(DECK));
    show(&mut rt, SceneId::CultivationLobby, &lobby(20));
    let open = training(20, 0, &[(1, Some(1), 40), (2, Some(0), 60)]);
    let mut hidden = open.clone();
    let page = hidden.selected_tile_detail.as_mut().unwrap();
    (page.partners[0].bond_pct, page.vital_delta_pct) = (None, None);
    let read = |rt: &RuntimeController| {
        let tile = rt.vision_tracker.bundle.as_ref().unwrap().tiles[0].as_ref().unwrap();
        (tile.vital_delta_pct, tile.partners.iter().map(|p| p.bond_pct).collect::<Vec<_>>())
    };
    for _ in 0..3 {
        show(&mut rt, SceneId::Training, &hidden);
    }
    assert_eq!(read(&rt), (None, vec![None, Some(60)]));
    show(&mut rt, SceneId::Training, &open);
    assert_eq!(read(&rt), (Some(-10.0), vec![Some(40), Some(60)]));
    show(&mut rt, SceneId::Training, &hidden);
    assert_eq!(read(&rt), (Some(-10.0), vec![Some(40), Some(60)]));
}

/// The arrows of a list that is still fading in cannot be read.
#[test]
fn the_list_stays_open_until_it_has_told_the_count_but_not_for_ever() {
    use crate::vision_sweep::SweepAction;
    let mut rt = runtime();
    show(&mut rt, SceneId::SystemModal, &formation(DECK));
    show(&mut rt, SceneId::CultivationLobby, &badged_lobby(true));
    let page = |friend_done, friend_listed| ObservedControls {
        outing: uma_vision::ObservedOutingModal { cancel: Some((7, 8)), friend_done, friend_listed, ..Default::default() },
        ..Default::default()
    };
    let closes = |rt: &mut RuntimeController, page: &ObservedControls, now| {
        matches!(rt.vision_tracker.drive_outing_peek(SceneId::Outing, page, None, now), Some(SweepAction::Tap(_)))
    };
    for (told, listed) in [(Some(2), Some(true)), (None, Some(false))] {
        rt.vision_tracker.note_outing_peek(20);
        assert!(!closes(&mut rt, &page(None, Some(true)), 1_000));
        assert!(!closes(&mut rt, &page(None, None), 1_400));
        assert!(closes(&mut rt, &page(told, listed), 1_500));
    }
    rt.vision_tracker.note_outing_peek(20);
    assert!(!closes(&mut rt, &page(None, Some(true)), 9_000));
    assert!(closes(&mut rt, &page(None, Some(true)), 11_000), "what cannot be read stays unknown");
    rt.vision_tracker.uaf.reading.missing = vec![FollowMissing::new("friend_stage", None, true)];
    assert!(!closes(&mut rt, &page(None, Some(true)), 12_000), "stay on the list during a targeted reread");
    assert!(closes(&mut rt, &page(Some(2), Some(true)), 12_100));
}

#[test]
fn a_follow_portrait_belongs_to_the_confirmed_person_and_current_board() {
    let mut rt = runtime();
    rt.catalog = Some(Arc::new(crate::runtime_tests::data_with_effectless_card().catalog));
    show(&mut rt, SceneId::SystemModal, &formation(DECK));
    show(&mut rt, SceneId::CultivationLobby, &lobby(20));
    let mut page = training(20, 0, &[(2, Some(0), 90), (6, None, 20), (8, Some(0), 30)]);
    let region = |x| uma_vision::AnchoredRegion { corners: [x, 0.1, x + 0.25, 0.25], zone: uma_core::AnchorZone::Scale };
    page.partner_portraits = vec![region(0.05), region(0.35), region(0.65)];
    let frame = Frame {
        frame_id: 5, width: 180, height: 320, format: uma_core::PixelFormat::Rgba8,
        captured_at_ms: 100, bytes: [150u8, 70, 40, 255].repeat(180 * 320).into(),
    };
    rt.follow.as_mut().unwrap().picture = Some(FollowPicture {
        frame, mapper: ViewportMapper::from_size(180, 320).unwrap(), hint: None, generation: 1,
        scene: SceneId::Training, tag: None, controls: Arc::new(page.clone()),
    });
    let board = status(&mut rt, SceneId::Training, &page).board.unwrap();
    let people = &board[0].partners;
    assert!(people[0].friendship && people[0].name.is_some());
    assert!(people[0].portrait.as_deref().unwrap().starts_with("/9j/"));
    assert_eq!(people[1].name.as_deref(), Some("秋川理事长"));
    assert!(people[1].portrait.is_some());
    assert!(people[2].name.is_none() && people[2].portrait.is_none());
    rt.follow.as_mut().unwrap().picture = None;
    let retained = status(&mut rt, SceneId::CultivationLobby, &lobby(20)).board.unwrap();
    assert_eq!(&retained[0].partners, people);
    let mut changed = DECK;
    changed.swap(2, 3);
    show(&mut rt, SceneId::SystemModal, &formation(changed));
    let revised = status(&mut rt, SceneId::Training, &page).board.unwrap();
    assert!(revised[0].partners.iter().all(|p| p.portrait.is_none()));
    let next = status(&mut rt, SceneId::Training, &training(21, 0, &[(2, Some(0), 90)])).board.unwrap();
    assert!(next[0].partners[0].portrait.is_none());
}

mod partial;
