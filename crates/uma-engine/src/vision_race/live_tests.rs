use super::*;

impl Replay {
    fn bind_live(&mut self, scene: SceneId, controls: &ObservedControls) -> Vec<u16> {
        let mut scr = screen(scene);
        scr.frame_id = self.frame.frame_id + 1;
        let mut ctx = ScenarioContext::new(&self.game, &scr, &self.cfg, 0);
        self.ctrl.bind_live(&mut ctx, controls);
        ctx.planned_race_turns
    }
}

#[test]
fn live_confirmation_requires_the_current_frame_and_handoff_drops_picker_state() {
    let mut replay = Replay::new();
    replay.enter(false);
    replay.cfg.races.allow_consecutive = Some(true);
    replay.cfg.races.follow_reservations = true;
    let modal = RaceConfirmModal {
        premium_currency: false, course: None,
            kind: RaceConfirmKind::ConsecutiveWarning,
        displayed_title: Some("alpha".into()),
        streak: Some(2),
        proceed: Some((4, 5)),
        cancel: Some((8, 9)),
    };
    let mut controls = ObservedControls::default();
    controls.race.confirmation = Some((replay.frame.frame_id, modal.clone()));
    replay.bind_live(SceneId::RaceEntry, &controls);
    assert!(replay.ctrl.follow_reservations);
    assert!(
        replay
            .observe(SceneId::RaceEntry, controls.clone())
            .is_none()
    );
    controls.race.confirmation = Some((replay.frame.frame_id + 1, modal));
    replay.bind_live(SceneId::RaceEntry, &controls);
    assert!(matches!(
        replay.observe(SceneId::RaceEntry, controls),
        Some(ActionIntent::Tap { x: 4, .. })
    ));
    replay.ctrl.style.selected = Some(RunningStyle::Pace);
    replay.ctrl.style.awaiting_readback = Some(RunningStyle::Late);
    replay.ctrl.clear_uncommitted();
    assert!(replay.ctrl.style.selected.is_none() && replay.ctrl.style.awaiting_readback.is_none());
    assert!(!replay.ctrl.confirming_entry);
}

#[test]
fn first_win_is_published_only_after_advancing_beyond_a_retry() {
    let mut replay = Replay::new();
    let mut controls = ObservedControls::default();
    replay.game.turn = 12;
    controls.race.finish_rank = Some(1);
    replay.bind_live(SceneId::RaceResult, &controls);
    assert_eq!(
        replay.ctrl.first_win.outstanding(&replay.game.identity),
        None
    );
    replay.bind_live(SceneId::RaceEntry, &ObservedControls::default());
    controls.race.finish_rank = Some(2);
    replay.bind_live(SceneId::RaceResult, &controls);
    replay.game.turn = 13;
    assert_eq!(
        replay.bind_live(SceneId::CultivationLobby, &ObservedControls::default()),
        vec![12]
    );
    assert_eq!(
        replay.ctrl.first_win.outstanding(&replay.game.identity),
        Some(true)
    );
    controls.race.finish_rank = Some(1);
    replay.bind_live(SceneId::RaceResult, &controls);
    replay.game.turn += 1;
    assert!(
        replay
            .bind_live(SceneId::Training, &ObservedControls::default())
            .is_empty()
    );
    assert_eq!(
        replay.ctrl.first_win.outstanding(&replay.game.identity),
        Some(false)
    );
}
