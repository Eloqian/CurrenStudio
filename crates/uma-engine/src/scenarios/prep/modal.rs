use super::*;
use crate::scenarios::{ScenarioContext, ScenarioRouter, button};

/// Evidence read from the current dialog, independent of the page behind it.
#[derive(Debug, Clone)]
pub enum PrepModal {
    /// None while a card is not read. The dialog of the next event can name its cards differently.
    CareerMode { difficulty: Option<EventDifficulty>, accept: Point },
    /// Asks before it fills both parent slots, or before it borrows one.
    Parents { borrow: bool, accept: Point, cancel: Point },
    Unverified,
}

const MODE_ANSWER_MS: u64 = 6_000;
/// Page animations settle well within this time, as they do before a stop.
const MODE_LOOK_MS: u64 = 4_000;

impl ScenarioRouter {
    /// The server answers these dialogs. Below their buttons lies the bottom bar of the page
    /// behind them, so a second tap too early opens another menu.
    fn answer(&self, now_ms: u64, at: Point, reason: &str) -> ActionIntent {
        let sent = self.last_nav_tap.is_some_and(|(scene, _, x, y, ms, _)| {
            scene == SceneId::SystemModal && (x, y) == at && now_ms.saturating_sub(ms) < MODE_ANSWER_MS
        });
        if sent { wait("await the answer to the dialog") } else { tap(at, reason) }
    }

    pub(in crate::scenarios) fn decide_prep_modal(
        &mut self,
        ctx: &ScenarioContext<'_>,
        modal: &PrepModal,
    ) -> ActionIntent {
        let cfg = &ctx.config.prep;
        let state = &mut self.prep_deck;
        state.sync_run(Some(&ctx.game.identity.run_id));
        match modal {
            PrepModal::CareerMode { difficulty, accept } => {
                let want = cfg.event_difficulty_tier;
                let card = match difficulty {
                    Some(shown) if shown.selected == want => Some(None),
                    Some(shown) => button(&shown.buttons, want).map(Some),
                    None => None,
                };
                if let Some(card) = card {
                    state.mode_unread_ms = None;
                    if let Some(card) = card {
                        return tap(card, "select event difficulty");
                    }
                } else if ctx.now_ms.saturating_sub(*state.mode_unread_ms.get_or_insert(ctx.now_ms)) < MODE_LOOK_MS {
                    return wait("await the career mode cards");
                } else if !state.mode_known {
                    tracing::warn!(want, public_event = "career mode not found, keeping the choice of the game", "career mode dialog");
                }
                state.mode_known = true;
                self.answer(ctx.now_ms, *accept, "confirm career mode")
            }
            PrepModal::Parents { borrow, accept, cancel } => {
                let keep = cfg.preserve_current_parents_and_deck;
                let (own, guest) = (cfg.legacy_self_filter.is_active(), cfg.legacy_friend_filter.is_active());
                let ours = !keep && if *borrow { guest } else { !own && !guest };
                if ours {
                    self.answer(ctx.now_ms, *accept, "confirm the parents")
                } else {
                    self.answer(ctx.now_ms, *cancel, "keep the parents")
                }
            }
            // The dialog fades out after its button. That picture changes no choice.
            PrepModal::Unverified => wait("await verified preparation dialog"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime_tests::{proposal, screen};
    use crate::{StateCommitter, Watchdog};
    use uma_core::{AppConfig, StateSource};

    fn setup() -> (crate::CommittedSnapshot, ScenarioRouter) {
        let game = StateCommitter::new("test", StateSource::Vision)
            .commit(proposal("run"))
            .unwrap();
        let router = ScenarioRouter::new(Default::default(), Watchdog::new(5_000, 20_000, 60_000, 0));
        (game, router)
    }

    fn reason(intent: &ActionIntent) -> &str {
        match intent {
            ActionIntent::Tap { reason, .. } | ActionIntent::Wait { reason, .. } | ActionIntent::Stop { reason } => reason,
            other => panic!("{other:?}"),
        }
    }

    fn mode(selected: u8, buttons: &[u8]) -> PrepModal {
        let buttons = buttons.iter().map(|&id| (id, (i32::from(id) + 1, 4))).collect();
        PrepModal::CareerMode { difficulty: Some(EventDifficulty { selected, buttons }), accept: (518, 1184) }
    }

    struct Start { game: crate::CommittedSnapshot, router: ScenarioRouter, cfg: AppConfig }

    impl Start {
        fn new(tier: u8) -> Self {
            let (game, router) = setup();
            let mut cfg = AppConfig::default();
            cfg.prep.event_difficulty_tier = tier;
            Self { game, router, cfg }
        }

        /// One page with every button in sight, dispatched like a live tap.
        fn page(&mut self, scene: SceneId, now_ms: u64, set: impl FnOnce(&mut PrepObservation)) -> ActionIntent {
            let screen = screen(scene);
            let mut ctx = ScenarioContext::new(&self.game, &screen, &self.cfg, now_ms);
            ctx.prep = PrepObservation {
                run_id: Some(self.game.identity.run_id.clone()), confirm_button: Some((9, 10)),
                cancel_button: Some((7, 8)), home_button: Some((3, 3)), scenario_button: Some((5, 6)),
                friend_slot_button: Some((6, 6)), ..Default::default()
            };
            set(&mut ctx.prep);
            let intent = self.router.propose(&ctx).intent;
            self.router.note_nav_dispatched(scene, None, now_ms, &intent);
            intent
        }

        fn dialog(&mut self, now_ms: u64, modal: PrepModal) -> ActionIntent {
            self.page(SceneId::SystemModal, now_ms, |prep| prep.modal = Some(modal))
        }
    }

    #[test]
    fn the_wanted_mode_is_selected_and_then_accepted_once() {
        let mut start = Start::new(1);
        assert!(matches!(start.dialog(0, mode(0, &[1])), ActionIntent::Tap { x: 2, y: 4, .. }));
        assert!(matches!(start.dialog(2_000, mode(1, &[0])), ActionIntent::Tap { x: 518, .. }));
        // The server answers. Below the button lies the bottom bar of the page behind.
        assert!(matches!(start.dialog(3_600, mode(1, &[0])), ActionIntent::Wait { .. }));
        assert!(matches!(start.dialog(3_700, PrepModal::Unverified), ActionIntent::Wait { .. }));
        assert!(matches!(start.dialog(8_100, mode(1, &[0])), ActionIntent::Tap { x: 518, .. }));
        // The run knows its mode, so neither page behind the dialog is left for it.
        assert!(matches!(start.page(SceneId::PrepDeck, 9_000, |_| {}), ActionIntent::Tap { x: 9, .. }));
        assert!(matches!(start.page(SceneId::PrepConfirm, 12_000, |_| {}), ActionIntent::Tap { x: 9, .. }));
    }

    /// 23 December, 21:35:59: the cards of a new event were not read and the start stood still for good.
    #[test]
    fn a_mode_dialog_with_unknown_cards_keeps_the_choice_of_the_game() {
        for (tier, difficulty) in [(0, None), (1, None), (1, Some(EventDifficulty { selected: 0, buttons: vec![] }))] {
            let mut start = Start::new(tier);
            let modal = || PrepModal::CareerMode { difficulty: difficulty.clone(), accept: (518, 1184) };
            for at in [0, 1_000, 3_900] {
                assert_eq!(reason(&start.dialog(at, modal())), "await the career mode cards");
            }
            assert!(matches!(start.dialog(4_000, modal()), ActionIntent::Tap { x: 518, .. }));
            assert!(matches!(start.page(SceneId::PrepConfirm, 7_000, |_| {}), ActionIntent::Tap { x: 9, .. }), "{tier}");
        }
        // One picture without its cards decides nothing.
        let mut start = Start::new(1);
        let unread = || PrepModal::CareerMode { difficulty: None, accept: (518, 1184) };
        start.dialog(0, unread());
        assert!(matches!(start.dialog(3_000, mode(0, &[1])), ActionIntent::Tap { x: 2, .. }));
        assert!(matches!(start.dialog(6_000, unread()), ActionIntent::Wait { .. }));
    }

    #[test]
    fn a_session_behind_the_mode_dialog_goes_home_once() {
        let mut start = Start::new(1);
        assert_eq!(reason(&start.page(SceneId::PrepConfirm, 0, |_| {})), "go home to begin the start anew");
        assert_eq!(reason(&start.page(SceneId::PrepDeck, 2_000, |_| {})), "return home before the start");
        start.page(SceneId::Home, 4_000, |_| {});
        // From home every page was passed, and no dialog came: there is no event.
        assert!(matches!(start.page(SceneId::PrepDeck, 9_000, |_| {}), ActionIntent::Tap { x: 9, .. }));
        assert!(matches!(start.page(SceneId::PrepConfirm, 12_000, |_| {}), ActionIntent::Tap { x: 9, .. }));
        // A pause makes the run forget it.
        start.router.clear_uncommitted();
        assert!(matches!(start.page(SceneId::PrepConfirm, 15_000, |_| {}), ActionIntent::Tap { x: 7, .. }));
    }

    #[test]
    fn the_trainee_is_judged_on_the_last_page_only_by_a_session_that_began_there() {
        let wanted = |start: &mut Start| start.cfg.prep.trainee_id = Some(42);
        for shown in [None, Some(7)] {
            let mut start = Start::new(0);
            wanted(&mut start);
            let last = |start: &mut Start, at| start.page(SceneId::PrepConfirm, at, |p| p.observed_trainee_id = shown);
            assert_eq!(reason(&last(&mut start, 0)), "go home to begin the start anew");
            assert_eq!(reason(&start.page(SceneId::PrepDeck, 2_000, |_| {})), "return home before the start");
            start.page(SceneId::Home, 4_000, |_| {});
            // The trainee page was passed on the way, and it is only left with the right name.
            assert!(matches!(start.page(SceneId::PrepDeck, 8_000, |_| {}), ActionIntent::Tap { x: 9, .. }));
            assert!(matches!(last(&mut start, 11_000), ActionIntent::Tap { x: 9, .. }), "{shown:?}");
        }
        let mut start = Start::new(0);
        wanted(&mut start);
        assert!(matches!(start.page(SceneId::PrepConfirm, 0, |p| p.observed_trainee_id = Some(42)), ActionIntent::Tap { x: 9, .. }));
        assert!(matches!(start.page(SceneId::PrepConfirm, 3_000, |_| {}), ActionIntent::Tap { x: 9, .. }), "read once is enough");
    }

    /// 24 December, 15:46:39: the deck showed through the opening career and its borrow list was opened.
    #[test]
    fn the_deck_behind_the_start_is_left_alone_until_another_page_comes() {
        let mut start = Start::new(0);
        start.cfg.prep.borrow_card_id = Some(30149);
        assert_eq!(reason(&start.page(SceneId::PrepDeck, 0, |_| {})), "open friend support picker");
        assert!(matches!(start.page(SceneId::PrepConfirm, 2_000, |_| {}), ActionIntent::Tap { x: 9, .. }));
        for at in [3_500, 5_000, 6_500] {
            assert_eq!(reason(&start.page(SceneId::PrepDeck, at, |_| {})), "await the career page");
            start.page(SceneId::Unknown, at + 500, |_| {});
        }
        // A refusal is another page, and the deck behind it is worked on again.
        start.page(SceneId::StaminaRecovery, 8_000, |p| p.stamina_item = Some((1, 1)));
        start.router.natural_tp.end_hold();
        assert_eq!(reason(&start.page(SceneId::PrepDeck, 9_500, |_| {})), "open friend support picker");
        // The green button of the trainee page has the same name and starts nothing.
        start.page(SceneId::PrepTrainee, 11_000, |_| {});
        assert_eq!(reason(&start.page(SceneId::PrepDeck, 14_000, |_| {})), "open friend support picker");
    }

    #[test]
    fn a_parent_dialog_is_accepted_only_for_what_the_settings_ask() {
        let own = |cfg: &mut AppConfig| cfg.prep.legacy_self_filter.blue_stats = vec![uma_core::LegacyBlueStat::Speed];
        let guest = |cfg: &mut AppConfig| cfg.prep.legacy_friend_filter.blue_stats = vec![uma_core::LegacyBlueStat::Speed];
        for (borrow, keep, by_own, by_guest, accepts) in [
            (false, false, false, false, true), (false, true, false, false, false), (false, false, true, false, false),
            (false, false, false, true, false), (true, false, false, true, true), (true, true, false, true, false),
            (true, false, true, false, false),
        ] {
            let mut start = Start::new(0);
            start.cfg.prep.preserve_current_parents_and_deck = keep;
            if by_own { own(&mut start.cfg) }
            if by_guest { guest(&mut start.cfg) }
            let modal = || PrepModal::Parents { borrow, accept: (500, 800), cancel: (200, 800) };
            let x = if accepts { 500 } else { 200 };
            let first = start.dialog(1_000, modal());
            assert!(matches!(first, ActionIntent::Tap { x: at, .. } if at == x), "{borrow} {keep}: {first:?}");
            assert!(matches!(start.dialog(3_000, modal()), ActionIntent::Wait { .. }), "the game may still answer");
        }
    }
}
