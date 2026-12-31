//! Join a successful navigation dispatch to a later Home observation of its owner.
use super::*;
use crate::SessionRunStatus;
use uma_core::SnapshotIdentity;

#[derive(Debug)]
pub(crate) struct PendingReturn {
    origin: SnapshotIdentity,
    sent_frame: u64,
}

/// Final stats may appear on different result pages.
#[derive(Debug, Default)]
pub(crate) struct RunEvidence {
    owner: Option<SnapshotIdentity>,
    rank: Option<String>,
    factors: Option<String>,
    /// The accepted roll first.
    rolls: Vec<crate::vision_factor::RolledFactors>,
    accepted: Option<crate::FactorChoice>,
    skills: Option<usize>,
    /// One race per turn. Conflicting observations disqualify that race alone.
    jewels: std::collections::BTreeMap<u16, Option<u16>>,
    final_five_status: Option<[u16; 5]>,
}

impl RunEvidence {
    pub(crate) fn note_accepted_rolls(
        &mut self, rolls: Vec<crate::vision_factor::RolledFactors>, choice: Option<crate::FactorChoice>,
    ) {
        self.rolls = rolls;
        self.accepted = choice;
    }

    pub(crate) fn accepted_roll(&self) -> Option<&uma_vision::ObservedFactorScreen> {
        self.rolls.first().map(|roll| &roll.factors)
    }

    pub(super) fn confirmed_jewels(&self) -> Option<u32> {
        let mut seen = self.jewels.values().flatten().copied().map(u32::from);
        Some(seen.next()? + seen.sum::<u32>())
    }

    pub(crate) fn rank_str(&self) -> Option<&str> {
        self.rank.as_deref()
    }
}

fn same_career(a: &SnapshotIdentity, b: &SnapshotIdentity) -> bool {
    a.instance_id == b.instance_id && a.run_id == b.run_id && a.source_epoch == b.source_epoch
}

impl RunEvidence {
    fn observe(
        &mut self, game: &CommittedSnapshot, parity: &ParityFrameControls,
        final_reading: Option<[Option<u16>; 5]>,
    ) {
        if self
            .owner
            .as_ref()
            .is_none_or(|id| !same_career(id, &game.identity))
        {
            *self = Self {
                owner: Some(game.identity.clone()),
                ..Default::default()
            };
        }
        if let Some(turn) = game.valid_turn() {
            if game.scene == SceneId::RaceEntry {
                // As with finish rank, entering a replay withdraws that attempt.
                self.jewels.remove(&turn);
            } else if game.scene == SceneId::RaceResult && let Some(n) = parity.race_jewels.filter(|&n| n > 0) {
                self.jewels.entry(turn).and_modify(|known| {
                    if *known != Some(n) { *known = None; }
                }).or_insert(Some(n));
            }
        }
        // A final reading belongs to one verified result frame. Never combine partial
        // readings with each other or with the last in-career HUD snapshot.
        if let Some([Some(a), Some(b), Some(c), Some(d), Some(e)]) = final_reading {
            self.final_five_status = Some([a, b, c, d, e]);
        }
        if let Some(rank) = &parity.run_summary_eval_rank {
            self.rank = Some(rank.clone());
        }
        if let Some(factors) = &parity.run_summary_factors {
            self.factors = Some(factors.clone());
        }
        if let Some(n) = parity.run_summary_skills_learned {
            self.skills = Some(n);
        }
    }
}

impl RuntimeController {
    /// A paused return is already dispatched. The next fresh observation validates its owner.
    pub(crate) fn on_return_status(&mut self, next: &SessionRunStatus) {
        if matches!(next, SessionRunStatus::Running)
            && let Some(run) = &self.post_career_run_id
        {
            self.vision_skill_shop.restore_post_career(run);
        }
        if matches!(next, SessionRunStatus::Idle | SessionRunStatus::Complete) {
            self.legacy_list = None;
            self.parity.pending_return = None;
            self.parity.run_evidence = RunEvidence::default();
        }
    }

    /// The page of the kept trainee ends a career, and so does the button that leads Home.
    /// The next Home picture settles it once, however many taps led there.
    pub(crate) fn note_return_home(&mut self, origin: &SnapshotIdentity, sent_frame: u64) {
        self.parity.pending_return = Some(PendingReturn { origin: origin.clone(), sent_frame });
    }

    pub(crate) fn pending_return(&self, owner: &SnapshotIdentity) -> Option<&PendingReturn> {
        self.parity.pending_return.as_ref().filter(|p| same_career(&p.origin, owner))
    }
}

pub(crate) fn observe_return(
    rt: &mut RuntimeController,
    game: Option<&CommittedSnapshot>,
    screen: &ScreenSnapshot,
    cfg: &AppConfig,
    parity: &mut ParityFrameControls,
    can_settle: bool,
) -> Option<String> {
    if screen.scene == SceneId::CareerPlayback { return None; }
    let g = game.filter(|g| g.fresh)?;
    if screen.stable {
        let evidence = &mut rt.parity.run_evidence;
        evidence.observe(g, parity, parity.final_five_status);
    }
    let Some(pending) = rt.pending_return(&g.identity) else {
        rt.parity.pending_return = None;
        return None;
    };
    if !can_settle
        || !screen.stable
        || screen.scene != SceneId::Home
        || screen.frame_id <= pending.sent_frame
    {
        return None;
    }
    let evidence = &rt.parity.run_evidence;
    parity.run_summary_eval_rank.clone_from(&evidence.rank);
    parity.run_summary_factors = Some(crate::parity_ops::format_rolls(&evidence.rolls))
        .filter(|s| !s.is_empty())
        .or_else(|| evidence.factors.as_ref().map(|brief| format!("因子：{brief}")));
    parity.run_summary_skills_learned = evidence.skills;
    let final_stats = evidence.final_five_status;
    // The page in the game decides who is trained. The setting may leave the choice to it.
    let trainee_id = rt.vision_tracker.uma_id.and_then(|id| u32::try_from(id).ok());
    let trainee_name = trainee_id.or(cfg.prep.trainee_id).map(|id| {
        rt.catalog
            .as_deref()
            .and_then(|c| c.trainee_by_id(id))
            .map(|c| c.character_name.as_ref().unwrap_or(&c.name).clone())
            .unwrap_or_else(|| format!("#{id}"))
    });
    let pending = rt.parity.pending_return.take()?;
    rt.router
        .mark_vision_run_completed(&pending.origin)
        .then(|| {
            let factors = rt.parity.run_evidence.accepted.take();
            rt.finish_report(&pending.origin, Some(rt.router.completed_runs()), trainee_id, final_stats, factors);
            rt.vision_tracker.note_run_completed();
            rt.parity.record_run_completed(
                cfg,
                Some(g),
                Some(rt.vision_tracker.alarms_used_in_run),
                parity,
                true,
                trainee_name,
                final_stats,
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        EngineService,
        runtime_tests::{proposal, screen},
    };

    #[test]
    fn final_status_requires_one_complete_post_career_reading_from_the_owner() {
        let service = EngineService::new(AppConfig::default());
        let mut game = service.commit_vision(proposal("first")).unwrap();
        let mut evidence = RunEvidence::default();
        let controls = ParityFrameControls::default();
        evidence.observe(&game, &controls, None);
        assert!(game.valid_five_status().is_some());
        assert_eq!(evidence.final_five_status, None);
        evidence.observe(&game, &controls, Some([Some(500), None, Some(500), Some(500), Some(500)]));
        assert_eq!(evidence.final_five_status, None);
        evidence.observe(&game, &controls, Some([Some(500); 5]));
        evidence.observe(&game, &controls, None);
        assert_eq!(evidence.final_five_status, Some([500; 5]));
        game.identity.source_epoch.0 += 1;
        evidence.observe(&game, &controls, None);
        assert_eq!(evidence.final_five_status, None);
    }

    #[test]
    fn detached_observer_keeps_hud_state_and_suppresses_routing() {
        let svc = EngineService::new(AppConfig::default());
        svc.set_run_status(SessionRunStatus::Running);
        let frame = uma_core::Frame {
            frame_id: 1,
            width: 24,
            height: 24,
            format: uma_core::PixelFormat::Rgba8,
            captured_at_ms: 1,
            bytes: vec![0; 24 * 24 * 4].into(),
        };
        let mapper = uma_core::ViewportMapper::from_size(24, 24).unwrap();
        svc.runtime_bridge().step_observation_with_hint(
            &frame,
            &mapper,
            true,
            None,
            1,
            Some((SceneId::Home, None)),
        );
        let snapshot = svc.snapshot();
        assert_eq!(snapshot.game.unwrap().scene, SceneId::Home);
        assert!(
            matches!(snapshot.latest_flow_intent,Some(ActionIntent::Wait{reason,..}) if reason=="vision controls unavailable")
        );
    }

    #[test]
    fn paused_dispatched_return_waits_for_fresh_same_career_home_once() {
        let cfg = AppConfig::default();
        let svc = EngineService::new(cfg.clone());
        let game = svc.commit_vision(proposal("first")).unwrap();
        let mut rt = svc.runtime.lock().unwrap();
        rt.note_return_home(&game.identity, 1);
        rt.on_return_status(&SessionRunStatus::paused("operator"));
        rt.invalidate_selections();
        let home = screen(SceneId::Home);
        let mut parity = ParityFrameControls::default();
        assert!(observe_return(&mut rt, Some(&game), &home, &cfg, &mut parity, false).is_none());

        rt.on_return_status(&SessionRunStatus::Running);
        let mut current = game.clone();
        current.fresh = false;
        for missing in [None, Some(&current)] {
            assert!(observe_return(&mut rt, missing, &home, &cfg, &mut parity, true).is_none());
            assert!(rt.parity.pending_return.is_some());
        }
        current.fresh = true;
        current.identity.commit_seq.0 += 1;
        assert!(observe_return(&mut rt, Some(&current), &home, &cfg, &mut parity, true).is_some());
        assert!(rt.parity.pending_return.is_none());
        assert!(observe_return(&mut rt, Some(&current), &home, &cfg, &mut parity, true).is_none());
        assert!(!rt.router.mark_vision_run_completed(&game.identity));
    }

    #[test]
    fn return_observation_survives_popups_and_settles_only_once_at_home() {
        let cfg = AppConfig::default();
        let svc = EngineService::new(cfg.clone());
        let mut game = svc.commit_vision(proposal("first")).unwrap();
        let mut rt = svc.runtime.lock().unwrap();
        rt.note_return_home(&game.identity, 1);
        let mut parity = ParityFrameControls::default();
        for (i, scene) in [SceneId::SystemModal, SceneId::VeteranRoster, SceneId::SystemModal,
            SceneId::Home, SceneId::Home].into_iter().enumerate()
        {
            game.identity.commit_seq.0 += 1;
            let frame = ScreenSnapshot { frame_id: i as u64 + 2, ..screen(scene) };
            let result = observe_return(&mut rt, Some(&game), &frame, &cfg, &mut parity, true);
            assert_eq!(rt.pending_return(&game.identity).is_some(), i < 3);
            assert_eq!(result.is_some(), i == 3);
        }
    }

    #[test]
    fn only_distinct_career_rewards_reach_the_completion_notice() {
        let cfg = AppConfig::default();
        let svc = EngineService::new(cfg.clone());
        let mut game = svc.commit_vision(proposal("jewels")).unwrap();
        let mut rt = svc.runtime.lock().unwrap();
        let mut see = |scene, turn, amount, stable| {
            (game.scene, game.turn) = (scene, turn);
            let mut frame = screen(scene);
            frame.stable = stable;
            let mut parity = ParityFrameControls { race_jewels: amount, ..Default::default() };
            observe_return(&mut rt, Some(&game), &frame, &cfg, &mut parity, true);
        };
        use SceneId::{RaceEntry, RaceResult};
        see(SceneId::SystemModal, 10, Some(300), true);
        see(RaceResult, 12, Some(5), false);
        see(RaceResult, 14, Some(5), true);
        see(RaceEntry, 14, None, true);
        see(RaceResult, 16, Some(5), true);
        see(RaceResult, 16, Some(10), true);
        for _ in 0..3 { see(RaceResult, 20, Some(5), true); }
        see(RaceResult, 24, Some(5), true);
        assert_eq!(rt.parity.run_evidence.confirmed_jewels(), Some(10));
        rt.note_return_home(&game.identity, 1);
        game.scene = SceneId::Home;
        let home = screen(SceneId::Home);
        let note = observe_return(&mut rt, Some(&game), &home, &cfg, &mut Default::default(), true).unwrap();
        assert_eq!(note.matches("本局比赛获得宝石（已确认）：10 个").count(), 1);
        game.identity.run_id = "next".into();
        rt.note_return_home(&game.identity, 2);
        let note = observe_return(&mut rt, Some(&game), &home, &cfg, &mut Default::default(), true).unwrap();
        assert!(!note.contains("宝石"));
    }

    #[test]
    fn a_999_run_batch_finishes_only_after_its_last_distinct_home_receipt() {
        let mut cfg = AppConfig::default();
        cfg.policy.max_runs = 999;
        let svc = EngineService::new(cfg.clone());
        let mut game = svc.commit_vision(proposal("first")).unwrap();
        let mut rt = svc.runtime.lock().unwrap();
        let mut home = screen(SceneId::Home);
        let mut parity = ParityFrameControls::default();
        for run in 1..=999 {
            game.identity.run_id = format!("career-{run}");
            let sent_frame = run * 2;
            home.frame_id = sent_frame + 1;
            rt.note_return_home(&game.identity, sent_frame);
            assert!(!rt.router.batch_complete(), "before settling run {run}");
            assert!(observe_return(&mut rt, Some(&game), &home, &cfg, &mut parity, true).is_some());
            assert!(observe_return(&mut rt, Some(&game), &home, &cfg, &mut parity, true).is_none());
            assert_eq!(rt.router.batch_complete(), run == 999, "after settling run {run}");
        }
    }

    #[test]
    fn stop_or_changed_career_discards_dispatched_return() {
        let cfg = AppConfig::default();
        let svc = EngineService::new(cfg.clone());
        let game = svc.commit_vision(proposal("first")).unwrap();
        let mut rt = svc.runtime.lock().unwrap();
        for status in [SessionRunStatus::Idle, SessionRunStatus::Complete] {
            rt.note_return_home(&game.identity, 1);
            rt.on_return_status(&status);
            assert!(rt.parity.pending_return.is_none());
        }
        let mut other_run = game.clone();
        other_run.identity.run_id = "second".into();
        let mut other_instance = game.clone();
        other_instance.identity.instance_id = "other".into();
        let mut other_epoch = game.clone();
        other_epoch.identity.source_epoch.0 += 1;
        for other in [other_run, other_instance, other_epoch] {
            rt.note_return_home(&game.identity, 1);
            assert!(
                observe_return(
                    &mut rt,
                    Some(&other),
                    &screen(SceneId::Home),
                    &cfg,
                    &mut Default::default(),
                    true,
                )
                .is_none()
            );
            assert!(rt.parity.pending_return.is_none());
        }
        assert!(rt.parity.last_run_summary.is_none());
    }

    #[test]
    fn only_a_complete_result_frame_can_supply_final_stats_to_the_run() {
        use uma_core::{Frame, PixelFormat, ViewportMapper};
        let svc = EngineService::new(AppConfig::default());
        svc.set_frame_observer(Some(std::sync::Arc::new(|frame, _, _, _| {
            let mut stats = [Some(500); 5];
            match frame.frame_id {
                2 => stats[0] = None,
                3 => stats[1] = None,
                _ => {}
            }
            crate::ObservedControls {
                hud_turn: Some(uma_vision::VisionTurnObservation { five_status: stats, ..Default::default() }),
                ..Default::default()
            }
        })));
        let mapper = ViewportMapper::from_size(24, 24).unwrap();
        for id in 1..=4 {
            let frame = Frame {
                frame_id: id, width: 24, height: 24, format: PixelFormat::Rgba8,
                captured_at_ms: id, bytes: vec![0; 24 * 24 * 4].into(),
            };
            let scene = if id == 1 { SceneId::Training } else { SceneId::FactorResult };
            svc.runtime_bridge().step_observation_with_hint(&frame, &mapper, true, None, id, Some((scene, None)));
            assert_eq!(svc.runtime.lock().unwrap().parity.run_evidence.final_five_status,
                (id == 4).then_some([500; 5]));
        }
    }
}
