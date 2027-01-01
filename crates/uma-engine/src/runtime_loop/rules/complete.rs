//! Reads the turn until the network can be asked, and keeps its choice until it is carried out.
use super::*;
use crate::runtime_parity::state::{RuntimeController, RuntimeViews};
use crate::vision_sweep::SweepAction;
use crate::vision_uaf_reading::ReadingNeeds;
use uma_core::{ActionIntent, StateSource};

fn page_action(action: SweepAction) -> Option<ActionIntent> {
    match action {
        SweepAction::Tap(action) => Some(action),
        SweepAction::Wait(reason) => Some(crate::scenarios::wait(reason)),
        SweepAction::Done | SweepAction::Stuck => None,
    }
}

fn unread(rt: &mut RuntimeController, scene: SceneId, views: &std::sync::RwLock<RuntimeViews>, needs: ReadingNeeds) -> ActionIntent {
    let status = rt.vision_tracker.observation_status("uaf_reading", None, needs.raw.clone());
    views.write().expect("runtime views poisoned").vision_parity = Some(status);
    incomplete(rt, scene, needs)
}

/// A missing observation never requests a restart. The watchdog owns a stalled game.
fn incomplete(rt: &mut RuntimeController, scene: SceneId, needs: ReadingNeeds) -> ActionIntent {
    let tracker = &mut rt.vision_tracker;
    let plan = tracker.retry_plan(&needs);
    tracker.uaf.reading.missing = needs.items;
    let Some(plan) = plan else {
        return ActionIntent::Stop { reason: format!("uaf_input_incomplete:{}", needs.raw.join(",")) };
    };
    tracker.look_again(&plan, scene);
    rt.vision_sweeper.reset();
    crate::scenarios::wait("read what is missing once more")
}

/// The page stands still while the search works, and the search ends by itself.
/// A different input alone is not progress. The solver renews time only
/// for a further answer completed on this turn.
fn wait_for_search(rt: &mut RuntimeController) -> ActionIntent {
    let gap = rt.recovery.gap_ms;
    let waited = &mut rt.vision_tracker.uaf.reading.search_ms;
    *waited += gap;
    if *waited <= crate::uaf_search_process::ANSWER_LIMIT_MS {
        rt.router.skip_watchdog_time(gap);
        rt.recovery.skip_gap();
    }
    crate::scenarios::wait("await uaf search")
}

pub(super) fn uaf(
    solver: Option<&std::sync::Arc<uma_brain::UafSolver>>,
    views: &std::sync::RwLock<RuntimeViews>,
    rt: &mut RuntimeController,
    ctx: &mut ScenarioContext<'_>,
    controls: &ObservedControls,
    now_ms: u64,
) -> Option<ActionIntent> {
    let game = ctx.game;
    if game.scenario != ScenarioKind::Uaf || game.source != StateSource::Vision {
        return None;
    }
    let scene = ctx.screen.scene;
    let tracker = &mut rt.vision_tracker;
    let swaps = tracker.uaf.history.consulted_steps_this_turn;
    tracker.uaf.reading.bind(&game.identity.run_id, game.turn, swaps);
    let history = &tracker.uaf.history;
    let promised = rt.router.uaf.promised(
        &game.identity.run_id, game.turn, history.training_colors, history.consultations_remaining, swaps,
    );
    // The second swap of one choice needs no new reading.
    let decided = tracker.uaf.reading.decided.is_some() || promised.is_some_and(|p| p.swaps_left);
    if scene == SceneId::UafConsultation && !ctx.awaiting_receipt
        && controls.uaf.consultation.as_ref().is_some_and(|page| rt.router.uaf.contradicted_by(page))
    {
        // The cards are not those the swap was chosen for.
        rt.router.uaf.reset();
        tracker.forget_board();
        let mut needs = ReadingNeeds::default();
        needs.need("uaf_training_colors", "training_color", None, true);
        return Some(unread(rt, scene, views, needs));
    }
    // The date fades in after the buttons. Acting on the previous date would
    // repeat a rest or outing that has already used its turn.
    if scene == SceneId::CultivationLobby
        && controls.hud_turn.as_ref().and_then(|h| h.turn) != Some(game.turn)
    {
        return Some(crate::scenarios::wait("await turn date"));
    }
    let race_turn = ctx.race_owns_turn();
    if matches!(scene, SceneId::CultivationLobby | SceneId::Training) {
        tracker.uaf.reading.race_turn = race_turn;
        if race_turn {
            return None;
        }
    }
    if scene == SceneId::RaceEntry {
        if let Some((_, modal)) = &controls.race.confirmation
            && !rt.vision_race.owns_confirmation()
            && !decided && !race_turn && !tracker.uaf.reading.race_turn
            && let Some((x, y)) = modal.cancel
        {
            return Some(ActionIntent::Tap { x, y, reason: "close page to read the turn".into() });
        }
        // The confirmation and the paddock check their own entry.
        let list = controls.race_list.as_ref()?;
        let goal = game.valid_turn().is_some()
            && (list.is_race_day || list.cards.iter().any(|c| c.is_goal));
        if decided || race_turn || goal || tracker.uaf.reading.race_turn || list.back_button.is_none() {
            return None;
        }
        // Opened before a restart or by the player. Read the turn first.
        return Some(crate::scenarios::navigate(list.back_button, "return to lobby for race turn"));
    }
    if scene == SceneId::Outing && let Some(action) = tracker.drive_outing_peek(scene, controls, rt.card_db.as_ref(), now_ms) {
        return page_action(action);
    }
    if matches!(scene, SceneId::Outing | SceneId::UafConsultation) {
        // Opened before a restart or by the player. Leave it and read the turn first.
        let close = match scene {
            SceneId::UafConsultation => controls.uaf.consultation.as_ref().and_then(|c| c.cancel_button),
            _ => controls.outing.cancel,
        };
        return (!decided).then(|| crate::scenarios::navigate(close, "close page to read the turn"));
    }
    if scene == SceneId::SystemModal
        && let Some(action) = tracker.drive_deck(scene, controls)
    {
        return page_action(action);
    }
    if scene == SceneId::SystemModal
        && controls.trainee_status.is_some()
        && !rt.vision_skill_shop.inspecting_aptitudes()
    {
        return page_action(tracker.drive_condition_page(controls, now_ms));
    }
    if !matches!(
        scene,
        SceneId::Training | SceneId::CultivationLobby | SceneId::UafSportOverview
    ) {
        return None;
    }
    if ctx.awaiting_receipt {
        // The date alone cannot tell a lost tap from one still playing. The lobby can.
        if ctx.receipt_resumed && scene == SceneId::Training
            && let Some(back) = controls.dismiss_notice
        {
            return Some(crate::scenarios::tap(back, "return to lobby to settle the last action"));
        }
        return Some(crate::scenarios::wait("await uaf action receipt"));
    }
    if decided {
        return None;
    }
    if tracker.turn_bundle(game).is_none() {
        // A start on this page has no date to read. The router closes the overview.
        let back = controls.dismiss_notice.filter(|_| scene == SceneId::Training);
        return (scene != SceneId::UafSportOverview)
            .then(|| crate::scenarios::navigate(back, "return to lobby for turn baseline"));
    }
    if let Some(kept) = promised {
        // The router closes the overview.
        return if scene == SceneId::UafSportOverview { None } else { super::promise::fulfil(rt, ctx, controls, now_ms, kept.slot) };
    }
    // Whatever was planned from an earlier reading is over, and nothing awaits a receipt.
    rt.router.uaf.reset();
    let peek = tracker.drive_deck(scene, controls).or_else(|| tracker.drive_conditions(scene, controls))
        .or_else(|| tracker.drive_outing_peek(scene, controls, rt.card_db.as_ref(), now_ms)).or_else(|| {
        crate::vision_career_uaf::drive_uaf_overview_peek(
            scene, controls, tracker, &mut rt.vision_sweeper, now_ms,
        )
    });
    if scene == SceneId::UafSportOverview && peek.is_none() {
        return None;
    }
    let (action, progress) = match peek {
        Some(act) => (act, false),
        None => {
            let refs = crate::PartnerReferences {
                cards: rt.card_db.as_ref(),
                portraits: rt.partner_index.as_deref(),
                deck_seen: tracker.uaf.deck_seen,
            };
            rt.vision_sweeper.step(
                game,
                scene,
                ctx.screen.frame_id,
                now_ms,
                controls,
                tracker,
                refs,
            )
        }
    };
    if progress && !tracker.uaf.reading.reread {
        rt.router.note_sweep_progress(now_ms);
    }
    match action {
        SweepAction::Stuck => {
            let pending = tracker.bundle.as_ref().map_or(0, |b| b.target_mask & !b.swept_mask);
            let mut needs = ReadingNeeds::default();
            for slot in (0..5).filter(|slot| pending & (1 << slot) != 0) {
                needs.need(&format!("tile_{}", slot + 1), "training_slot", Some(slot), true);
            }
            Some(unread(rt, scene, views, needs))
        }
        SweepAction::Tap(a) => {
            rt.burst.begin(&a, &rt.vision_tracker, now_ms);
            Some(a)
        }
        SweepAction::Wait(reason) => Some(crate::scenarios::wait(reason)),
        SweepAction::Done => {
            let (status, needs) = materialize_vision_solve(solver, rt, game, ctx.config)?;
            after_solve(status, needs, views, rt, scene)
        }
    }
}

/// Waits for the search, reads what is missing again, or releases the solved turn.
fn after_solve(
    status: crate::VisionParityStatus,
    needs: ReadingNeeds,
    views: &std::sync::RwLock<RuntimeViews>,
    rt: &mut RuntimeController,
    scene: SceneId,
) -> Option<ActionIntent> {
    let searching = status.solver_tier == super::solve::UAF_SEARCHING;
    views.write().expect("runtime views poisoned").vision_parity = Some(status);
    if searching {
        return Some(wait_for_search(rt));
    }
    if !needs.complete() {
        return Some(incomplete(rt, scene, needs));
    }
    rt.vision_tracker.uaf.reading.missing.clear();
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watchdog::StallLevel;

    #[test]
    fn a_missing_mood_keeps_all_five_previews_until_the_lobby_is_read() {
        let (svc, taps, _ledger) = crate::runtime_loop::burst::tests::session(26);
        let game = svc.committer.read().unwrap().latest().unwrap().clone();
        let mut owner = svc.runtime.lock().unwrap();
        let rt = &mut *owner;
        let board = rt.vision_tracker.bundle.as_mut().unwrap();
        board.tiles = std::array::from_fn(|slot| Some(uma_vision::ObservedTileDetail { slot, ..Default::default() }));
        (board.swept_mask, board.sweep_complete) = (31, true);
        let missing = |mood| {
            let mut needs = ReadingNeeds::default();
            needs.need("tournament_wins", crate::vision_uaf_reading::TOURNAMENT_WINS_LOST, None, true);
            if mood { needs.need("mood", "mood", None, true); }
            needs
        };
        assert!(matches!(incomplete(rt, SceneId::Training, missing(true)), ActionIntent::Wait { .. }));
        let training = ObservedControls { selected_training: Some(3), dismiss_notice: Some((12, 35)), ..Default::default() };
        let (action, _) = rt.vision_sweeper.step(&game, SceneId::Training, 2, 2, &training, &mut rt.vision_tracker, Default::default());
        assert!(matches!(action, SweepAction::Tap(ActionIntent::Tap { x: 12, y: 35, .. })));
        let lobby = ObservedControls {
            training_entry: Some((20, 40)),
            hud_turn: Some(uma_vision::VisionTurnObservation {
                turn: Some(26), mood: Some(5), vital_pct: Some(80.), ..Default::default()
            }), ..Default::default()
        };
        rt.vision_tracker.observe_frame(
            &game.identity.instance_id, game.identity.source_epoch, &game.identity.run_id, game.scenario,
            SceneId::CultivationLobby, &lobby,
        );
        let (action, _) = rt.vision_sweeper.step(&game, SceneId::CultivationLobby, 3, 3, &lobby, &mut rt.vision_tracker, Default::default());
        assert!(matches!(action, SweepAction::Done));
        let board = rt.vision_tracker.bundle.as_ref().unwrap();
        assert_eq!((board.mood, board.swept_mask, board.sweep_complete), (Some(5), 31, true));
        assert!(board.tiles.iter().all(Option::is_some));
        let count = board.input_rev;
        for _ in 0..3 {
            assert!(matches!(incomplete(rt, SceneId::CultivationLobby, missing(true)), ActionIntent::Wait { .. }));
            let board = rt.vision_tracker.bundle.as_ref().unwrap();
            assert_eq!((board.swept_mask, board.lobby_vital_pct, board.input_rev), (31, Some(80.), count));
        }
        assert_eq!(taps.inputs(), 0);
    }

    #[test]
    fn a_hidden_bond_is_read_again_without_confirming_the_selected_training() {
        use uma_vision::{ObservedDeckSlot, ObservedPartner, ObservedTileDetail};
        let (svc, taps, _ledger) = crate::runtime_loop::burst::tests::session(10);
        let game = svc.committer.read().unwrap().latest().unwrap().clone();
        let db = crate::runtime_tests::packaged_cards();
        let mut owner = svc.runtime.lock().unwrap();
        let rt = &mut *owner;
        let refs = crate::PartnerReferences { cards: Some(db), portraits: None, deck_seen: true };
        let page = ObservedControls {
            selected_training: Some(2),
            selected_tile_detail: Some(ObservedTileDetail {
                slot: 2, stat_gains: [Some(1); 5], skill_pt_gain: Some(9), fail_rate: Some(0),
                vital_delta_pct: Some(-6.), partners: vec![ObservedPartner {
                    occupied: true, deck_slot: Some(0), ..Default::default()
                }], ..Default::default()
            }), ..Default::default()
        };
        let v = &mut rt.vision_tracker;
        v.deck_slots[0] = Some(ObservedDeckSlot {
            slot: 0, card_id: Some(30183), limit_break: Some(4), live_vector: None,
        });
        v.card_bonds[0] = Some(78);
        v.uaf.history.tile_level_gains = [Some(6); 5];
        v.uaf.history.training_colors = [Some(uma_core::UafSportColor::Blue); 5];
        v.bundle.as_mut().unwrap().max_vital = Some(104);
        v.bundle.as_mut().unwrap().mood = Some(5);
        for slot in [0, 1, 3, 4] {
            v.record_swept_tile(slot, ObservedTileDetail {
                slot, stat_gains: [Some(1); 5], skill_pt_gain: Some(9), fail_rate: Some(0),
                vital_delta_pct: Some(-6.), ..Default::default()
            }, None, refs);
        }
        for attempt in 0..3 {
            let v = &mut rt.vision_tracker;
            v.bundle.as_mut().unwrap().lobby_vital_pct = Some(80.);
            for elapsed in [0, 5100] {
                let ms = 6000 * attempt + elapsed;
                let (action, _) = rt.vision_sweeper.step(&game, SceneId::Training, ms, ms, &page, v, refs);
                assert!(matches!((action, elapsed), (SweepAction::Wait(_), 0) | (SweepAction::Done, 5100)));
            }
            assert!(v.bundle.as_ref().unwrap().tiles[2].is_none());
            let (_, needs) = v.assemble_uaf_input(&Default::default(), None, Some(db), Default::default()).unwrap();
            assert!(needs.items.iter().any(|m| m.blocking && m.slot == Some(2) && m.code == "training_slot"));
            // This fixture has no installed calendar. Keep only this page and the lost history.
            let mut gaps = ReadingNeeds::default();
            gaps.need("tile_3", "training_slot", Some(2), true);
            gaps.need("previous_turn_action", "previous_turn_action", None, true);
            assert!(matches!(incomplete(rt, SceneId::Training, gaps), ActionIntent::Wait { .. }));
            let board = rt.vision_tracker.bundle.as_ref().unwrap();
            assert_eq!(board.swept_mask, 0b11011);
            assert_eq!(board.target_mask & !board.swept_mask, 1 << 2);
            if attempt > 0 {
                assert!(board.has_training_baseline(), "no second lobby detour for a tile");
            }
        }
        assert_eq!(taps.inputs(), 0);
        assert!(svc.executor.lock().unwrap().as_ref().unwrap().ledger().active().is_none());
    }

    #[test]
    fn restart_recovery_discards_the_choice_from_a_conflicting_board() {
        use crate::runtime_loop::stop_proof;
        use uma_core::{UafAction, UafConsultationKind::RedToBlue, UafSportColor::*};

        let (svc, taps, _ledger) = crate::runtime_loop::burst::tests::session(10);
        let game = svc.committer.read().unwrap().latest().unwrap().clone();
        let cfg = svc.config_snapshot();
        let mut rt = svc.runtime.lock().unwrap();
        let views = std::sync::RwLock::new(RuntimeViews::default());
        let page = crate::runtime_tests::screen(SceneId::UafConsultation);
        let mut controls = ObservedControls::default();
        controls.uaf.consultation = Some(uma_vision::UafConsultationObservation {
            modal_visible: true, current_board: [Red, Blue, Yellow, Red, Blue].map(Some),
            remaining: Some(2), ..Default::default()
        });
        let run = &game.identity.run_id;
        let cards = [Red, Blue, Yellow, Red, Yellow];
        rt.vision_tracker.uaf.reading.bind(run, game.turn, 0);
        for attempt in 1..=2 {
            let tracker = &mut rt.vision_tracker;
            tracker.uaf.history.training_colors = cards.map(Some);
            tracker.uaf.history.tile_level_gains = [Some(4); 5];
            let board = tracker.bundle.as_mut().unwrap();
            board.uaf_state = Some(tracker.uaf.history.to_public_state(board.input_rev));
            tracker.uaf.observed_state.clone_from(&board.uaf_state);
            tracker.uaf.reading.decided = Some(crate::vision_uaf_reading::Decided::fixture(
                game.identity.clone(), UafAction::Train { consultation: RedToBlue, slot: 0 },
            ));
            assert!(rt.router.uaf.plan_consultation(run, game.turn, RedToBlue, 2, cards, 0));
            let mut ctx = ScenarioContext::new(&game, &page, &cfg, 1000);
            let intent = uaf(None, &views, &mut rt, &mut ctx, &controls, 1000).unwrap();
            assert!(matches!(intent, ActionIntent::Wait { .. }), "attempt {attempt}");
            assert!(rt.vision_tracker.uaf.reading.decided.is_none());
            assert!(rt.router.uaf.pre_swap_colors().is_none());
        }

        stop_proof::reset_for_restart(&mut rt, "uaf_input_incomplete");
        assert!(rt.vision_tracker.uaf.reading.decided.is_none());
        assert!(rt.router.uaf.pre_swap_colors().is_none());
        assert_eq!(rt.vision_tracker.uaf.history.training_colors, [None; 5]);
        assert_eq!(rt.vision_tracker.uaf.history.tile_level_gains, [None; 5]);
        let board = rt.vision_tracker.bundle.as_ref().unwrap();
        for state in [&board.uaf_state, &rt.vision_tracker.uaf.observed_state] {
            let state = state.as_ref().unwrap();
            assert_eq!(state.training_colors, [None; 5]);
            assert_eq!(state.input_rev, board.input_rev);
        }
        let lobby = crate::runtime_tests::screen(SceneId::CultivationLobby);
        let mut ctx = ScenarioContext::new(&game, &lobby, &cfg, 9000);
        let home = ObservedControls {
            hud_turn: Some(uma_vision::VisionTurnObservation {
                turn: Some(game.turn), vital_pct: Some(80.), ..Default::default()
            }),
            training_entry: Some((45, 130)), illness: Some(false), ..Default::default()
        };
        rt.vision_tracker.observe_frame(
            &game.identity.instance_id, game.identity.source_epoch, run, game.scenario, lobby.scene, &home,
        );
        let next = uaf(None, &views, &mut rt, &mut ctx, &home, 9000);
        assert!(matches!(next, Some(ActionIntent::Tap { x: 45, y: 130, .. })), "{next:?}");
        assert_eq!(taps.inputs(), 0);
    }

    /// Pictures of one unmoving page, one a second, while the search works.
    fn stalls(seconds: u64) -> (StallLevel, bool) {
        let mut rt = RuntimeController::from_config(&uma_core::AppConfig::default());
        rt.recovery.use_injected_time();
        rt.router.note_sweep_progress(0);
        let mut turn = crate::runtime_tests::proposal("searching");
        (turn.scenario, turn.max_turn) = (ScenarioKind::Uaf, 78);
        let game = crate::StateCommitter::new("test", StateSource::Vision).commit(turn).unwrap();
        let controls = ObservedControls {
            hud_turn: Some(uma_vision::VisionTurnObservation { turn: Some(game.turn), ..Default::default() }),
            ..Default::default()
        };
        rt.vision_tracker.observe_frame("test", game.identity.source_epoch, "searching", ScenarioKind::Uaf,
            SceneId::CultivationLobby, &controls);
        let views = std::sync::RwLock::new(RuntimeViews::default());
        let frame = |id| uma_core::Frame { width: 24, height: 24, format: uma_core::PixelFormat::Rgba8,
            bytes: vec![128; 24 * 24 * 4].into(), captured_at_ms: id, frame_id: id };
        let mut frozen = false;
        for second in 0..=seconds {
            frozen |= rt.recovery.observe_frame_semantic(&frame(second), SceneId::Training, Some((64, 1)), false, second * 1_000);
            let status = rt.vision_tracker.observation_status(super::super::solve::UAF_SEARCHING, None, Vec::new());
            let action = after_solve(status, ReadingNeeds::default(), &views, &mut rt, SceneId::Training);
            assert!(matches!(action, Some(ActionIntent::Wait { reason, .. }) if reason == "await uaf search"));
        }
        (rt.router.evaluate_watchdog(seconds * 1_000, SceneId::Training, false).level, frozen)
    }

    #[test]
    fn a_page_waiting_for_the_search_is_not_frozen_until_its_time_is_over() {
        let limit = crate::uaf_search_process::ANSWER_LIMIT_MS / 1_000;
        assert_eq!((limit, stalls(limit)), (72, (StallLevel::Healthy, false)));
        assert_eq!(stalls(limit + 59), (StallLevel::Major, false));
        assert_eq!(stalls(limit + 60).0, StallLevel::Critical);
        assert!(stalls(limit + 90).1);
    }
}
