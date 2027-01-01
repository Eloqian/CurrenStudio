use super::*;

#[test]
fn a_capped_gain_can_arrive_after_the_partner_is_identified() {
    let mut rt = runtime();
    show(&mut rt, SceneId::SystemModal, &formation(DECK));
    show(&mut rt, SceneId::CultivationLobby, &lobby(75));
    let mut page = training(75, 3, &[(2, Some(0), 100)]);
    page.selected_tile_detail.as_mut().unwrap().stat_gains[0] = None;
    show(&mut rt, SceneId::Training, &page);
    let b = rt.vision_tracker.bundle.as_ref().unwrap();
    let partial = b.tiles[3].as_ref().unwrap();
    assert_eq!(partial.stat_gains[0], None);
    assert_eq!(partial.partners[0].deck_slot, Some(2));
    assert_eq!(b.swept_mask, 0);
    assert!(!b.sweep_complete);
    page.selected_tile_detail.as_mut().unwrap().stat_gains[0] = Some(0);
    show(&mut rt, SceneId::Training, &page);
    let b = rt.vision_tracker.bundle.as_ref().unwrap();
    assert_eq!(b.tiles[3].as_ref().unwrap().stat_gains[0], Some(0));
    assert_eq!(b.swept_mask, 1 << 3);
}

#[test]
fn an_incomplete_preview_cannot_commit_history_from_a_capped_gain() {
    let mut rt = runtime();
    show(&mut rt, SceneId::SystemModal, &formation(DECK));
    show(&mut rt, SceneId::CultivationLobby, &lobby(6));
    let tracker = &mut rt.vision_tracker;
    for slot in 0..4 {
        let page = training(6, slot, &[(slot, None, 100)]);
        tracker.record_swept_tile(slot, page.selected_tile_detail.unwrap(), None, crate::PartnerReferences {
            cards: rt.card_db.as_ref(), portraits: rt.partner_index.as_deref(), deck_seen: true,
        });
    }
    let h = &mut tracker.uaf.history;
    h.sport_levels = [Some(10); 15];
    h.sport_level_last_turn = [Some(6); 15];
    h.training_colors = [Some(uma_core::UafSportColor::Red); 5];
    h.tile_level_gains = [8, 8, 8, 8, 6].map(Some);
    h.last_turn_not_train = None;
    let mut page = training(6, 4, &[(4, Some(2), 30)]);
    page.selected_tile_detail.as_mut().unwrap().stat_gains[0] = None;
    collect_training(&mut rt, SceneId::Training, &page);
    assert_eq!(rt.vision_tracker.uaf.history.last_turn_not_train, None);
    let full = training(6, 4, &[(4, Some(2), 30), (5, Some(4), 30)]);
    collect_training(&mut rt, SceneId::Training, &full);
    assert!(rt.vision_tracker.bundle.as_ref().unwrap().sweep_complete);
    assert_eq!(rt.vision_tracker.uaf.history.last_turn_not_train, None);
}
