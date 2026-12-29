use super::*;

pub(in crate::runtime_loop) fn observe_and_propose_vision(
    committer: &std::sync::RwLock<crate::StateCommitter>,
    runtime: &std::sync::Mutex<crate::runtime_parity::state::RuntimeController>,
    prev_game: Option<&CommittedSnapshot>,
    epoch: uma_core::SourceEpoch,
    scenario: ScenarioKind,
    screen: &ScreenSnapshot,
    controls: &ObservedControls,
) -> bool {
    let scene = screen.scene;
    let inst_id = committer
        .read()
        .expect("committer rwlock poisoned")
        .instance_id()
        .to_owned();
    let (run_id, input_rev, locked_vital, observed_illness, conversion_ready, restored) = {
        let mut rt = runtime.lock().expect("runtime mutex poisoned");
        rt.check_career_scope(scene, controls);
        let hud_turn = controls.hud_turn.as_ref().and_then(|h| h.turn);
        let run_id = rt
            .vision_tracker
            .resolve_run_id(epoch, scenario, scene, hud_turn);
        if rt.vision_tracker.is_pending_rewind() {
            return false;
        }
        let restored = rt
            .vision_tracker
            .restore_checkpoint(&inst_id, scenario, scene, controls);
        crate::follow::end_turn(&mut rt, controls);
        rt.vision_tracker.observe_frame(&inst_id, epoch, &run_id, scenario, scene, controls);
        crate::follow::collect_training(&mut rt, scene, controls);
        rt.vision_tracker.trace_observation(screen, controls);
        let b = rt.vision_tracker.bundle.as_ref();
        (
            run_id,
            b.map_or(0, |v| v.input_rev),
            b.and_then(|v| v.vital_pct_rounded()),
            b.and_then(|v| v.illness),
            b.is_some_and(|v| v.sweep_complete),
            restored,
        )
    };
    let input = crate::runtime_parity::state::VisionProposalInput {
        prev_game,
        epoch,
        run_id: &run_id,
        input_rev,
        scenario,
        scene,
        hud: controls.hud_turn.as_ref(),
        locked_vital,
        observed_illness,
        conversion_ready,
    };
    let committed = crate::runtime_parity::state::vision_state_proposal(input).and_then(|prop| {
        committer
            .write()
            .expect("committer rwlock poisoned")
            .commit(prop)
            .ok()
    });
    if let (Some(restored), Some(game)) = (restored, committed.as_ref().or(prev_game))
        && game.identity.run_id == run_id
        && game.identity.source_epoch == epoch
    {
        let mut rt = runtime.lock().expect("runtime mutex poisoned");
        if let Some(grades) = restored.grades {
            let trainee = rt.vision_tracker.uma_id;
            grades.rebind(&mut rt.aptitudes, &game.identity, trainee);
        }
        if game.scenario == uma_core::ScenarioKind::Uaf {
            let rt = &mut *rt;
            rt.vision_race.restore_uaf_race_history(game, &rt.vision_tracker.uaf.history);
        }
        if let Some(result) = restored.uaf_finish {
            rt.vision_race.restore_uaf_finish(game, result);
        }
        if let Some((race_id, grade)) = restored.entered_race {
            rt.vision_race.restore_entered_race(game, race_id, grade);
        }
    }
    committed.is_some()
}
