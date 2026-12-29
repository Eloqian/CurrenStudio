//! Freeze, click-loop, and bounded emulator relaunch watchdog for unattended runs.

use std::collections::VecDeque;
use std::time::Instant;

use crate::watchdog::elapsed_ms;

use uma_core::{Frame, InputLease, SceneId};

mod capture;
mod daily;
mod download;
mod emulator;
pub(crate) use capture::CaptureLoss;
pub(crate) use emulator::RestartTicket;
#[cfg(test)]
mod regressions;

const FREEZE_THRESHOLD_MS: u64 = 90_000;
const RACE_ANIMATION_THRESHOLD_MS: u64 = 240_000;
const FREEZE_GAP_JUMP_MS: u64 = 300_000;
const LOOP_WINDOW_MS: u64 = 30_000;
const LOOP_TAP_THRESHOLD: usize = 25;
const RELAUNCH_COOLDOWN_MS: u64 = 45_000;
/// No page causes this, so only the count of consecutive restarts limits it.
const NOT_OPEN: &str = "game not open";
const MAX_CONSECUTIVE_RELAUNCHES: u8 = 3;

#[derive(Default)]
enum AppTarget {
    #[default]
    Unbound,
    Connected,
    UnsupportedClone(i32),
}

#[derive(PartialEq)]
pub(crate) struct PackageNotForeground(pub u64);

#[derive(Default)]
pub struct RecoveryMonitor {
    last_hash: Option<u64>,
    last_progress_hash: Option<u64>,
    app_target: AppTarget,
    bound_since: Option<Instant>,
    daily: Option<daily::Deadlines>,
    download: Option<download::Download>,
    last_observe_ms: Option<u64>,
    /// Between the last two pictures.
    pub(crate) gap_ms: u64,
    outage: capture::Outage,
    missing_package_frame: Option<PackageNotForeground>,
    freeze_since_ms: Option<u64>,
    last_semantic: Option<(SceneId, Option<(u16, u64)>)>,
    semantic_since_ms: Option<u64>,
    last_run: Option<String>,
    last_turn: Option<u16>,
    tap_history: VecDeque<(SceneId, i32, i32, u64)>,
    loop_triggered: bool,
    /// What the watchdog last saw, and on which page.
    stall: Option<(&'static str, Option<SceneId>)>,
    last_relaunch_ms: Option<u64>,
    consecutive_relaunches: u8,
    emulator: emulator::Emulator,
    pub(super) stops: super::stop_proof::StopProof,
}

impl RecoveryMonitor {
    /// The connected adapter owns the package name. It cannot safely target a clone yet.
    pub(crate) fn bind_app(&mut self, package: &str, clone_index: i32) {
        self.bound_since = Some(Instant::now());
        self.app_target = if package.trim().is_empty() {
            AppTarget::Unbound
        } else if clone_index != 0 {
            AppTarget::UnsupportedClone(clone_index)
        } else {
            AppTarget::Connected
        };
    }

    pub(crate) fn previous_scene(&self) -> Option<SceneId> {
        self.last_semantic.map(|(scene, _)| scene)
    }

    /// Forward one health observation to the normal ops + ledger dispatch path.
    pub(crate) fn signal_fault(&mut self, fault: PackageNotForeground) -> bool {
        self.missing_package_frame = (!matches!(self.app_target, AppTarget::Unbound)).then_some(fault);
        self.missing_package_frame.is_some()
    }

    /// The line stayed down through every attempt. A restart is the last one.
    pub(crate) fn note_outage(&mut self) {
        self.stall = Some(("no connection", Some(SceneId::ConnectionError)));
    }

    /// A declared wait stops the semantic clock until the next picture. Waits that can stand for
    /// hours on a still page stop the pixel clock too: for the TP of the next start, and for the
    /// game's own career except on Home, which moves all the time. A frozen game is then
    /// noticed by the tap it does not answer.
    pub(crate) fn note_wait(&mut self, intent: &uma_core::ActionIntent, scene: SceneId) -> bool {
        let Some(reason) = crate::scenarios::declared_wait(intent) else { return false };
        self.semantic_since_ms = None;
        use crate::scenarios::{WAIT_NATURAL_TP_REASON as TP, WAIT_OFFICIAL_AUTO_REASON as CAREER};
        if reason == TP || reason == CAREER && scene != SceneId::Home {
            self.freeze_since_ms = None;
        }
        true
    }

    /// The page had no reason to move since the last picture.
    pub(super) fn skip_gap(&mut self) {
        for since in [&mut self.freeze_since_ms, &mut self.semantic_since_ms].into_iter().flatten() { *since += self.gap_ms; }
    }

    pub(super) fn turn(&self) -> Option<u16> { self.last_turn }

    pub(super) fn game_closed(&self) -> bool {
        self.stall.is_some_and(|(what, _)| what == NOT_OPEN)
    }

    pub(super) fn stall_cause(&self) -> String {
        self.stall.map_or_else(|| "stalled".into(), |(what, page)| format!("{what} on {page:?}"))
    }

    pub(super) fn stall_code(&self) -> &'static str {
        match self.stall.map(|(cause, _)| cause) {
            Some(NOT_OPEN) => "game_not_open",
            Some("download") => "download_stalled",
            Some("no connection") => "no_connection",
            Some("repeated tap") => "repeated_tap",
            Some("still picture") => "still_picture",
            Some("no progress") => "no_progress",
            _ => "watchdog_stall",
        }
    }

    pub(crate) fn note_turn(&mut self, run_id: &str, turn: u16) {
        // The first run read after a start is not a new career.
        if self.last_run.as_deref() != Some(run_id) && self.last_run.replace(run_id.into()).is_some() {
            self.last_turn = None;
            self.stops.forget_restarts();
        }
        if turn > 0 && self.last_turn != Some(turn) {
            self.last_turn = Some(turn);
            self.consecutive_relaunches = 0;
            self.emulator.note_recovered();
        }
    }

    pub(crate) fn reset_freeze(&mut self) {
        self.outage = Default::default();
        self.missing_package_frame = None;
        self.freeze_since_ms = None;
        self.semantic_since_ms = None;
        self.last_semantic = None;
        self.last_progress_hash = None;
        self.last_hash = None;
        self.last_observe_ms = None;
        self.gap_ms = 0;
        self.download = None;
        self.clear_loop();
    }

    fn clear_loop(&mut self) {
        self.tap_history.clear();
        self.loop_triggered = false;
    }

    pub(crate) fn note_swipe(&mut self, now_ms: u64) {
        if self.last_hash.is_some() && self.last_progress_hash != self.last_hash {
            self.last_progress_hash = self.last_hash;
            self.semantic_since_ms = Some(elapsed_ms(self.bound_since, now_ms));
        }
    }

    #[cfg(test)]
    pub(crate) fn observe_frame(
        &mut self,
        frame: &Frame,
        scene: SceneId,
        downloading: bool,
        now_ms: u64,
    ) -> bool {
        self.observe_frame_semantic(frame, scene, None, downloading, now_ms)
    }

    pub(crate) fn observe_frame_semantic(
        &mut self,
        frame: &Frame,
        scene: SceneId,
        turn_revision: Option<(u16, u64)>,
        downloading: bool,
        now_ms: u64,
    ) -> bool {
        let now_ms = elapsed_ms(self.bound_since, now_ms);
        self.gap_ms = now_ms.saturating_sub(self.last_observe_ms.replace(now_ms).unwrap_or(now_ms));
        if matches!(scene, SceneId::DownloadPrompt | SceneId::ConnectionError) {
            // Maintenance and network retry belong to operations policy. The page
            // behind them could not move, so their time does not count against it.
            self.skip_gap();
            if let Some(download) = &mut self.download {
                download.interrupted(now_ms, self.gap_ms);
            }
            return false;
        }
        if downloading || (scene == SceneId::Unknown && self.download.is_some()) {
            let stalled = self.download.get_or_insert_with(|| download::Download::new(now_ms)).stalled(now_ms);
            if stalled {
                self.stall = Some(("download", None));
            }
            return stalled;
        }
        if self.download.take().is_some() {
            self.freeze_since_ms = Some(now_ms);
            self.semantic_since_ms = Some(now_ms);
        }
        let gap_jump = self.gap_ms >= FREEZE_GAP_JUMP_MS;
        let hash = crate::capture_loop::sampled_frame_hash(frame);
        if self.last_hash.replace(hash) != Some(hash) || gap_jump {
            self.freeze_since_ms = Some(now_ms);
        } else {
            self.freeze_since_ms.get_or_insert(now_ms);
        }
        // An unknown frame, spinner or a fresh commit of unchanged observations
        // cannot prove a successor. Preserve the last recognized scene across gaps.
        let key = (scene, turn_revision);
        let known = scene != SceneId::Unknown;
        let progressed = known && self.last_semantic != Some(key);
        // A tap can be the first evidence of its page. Only a later page
        // transition or a revision on that same page can clear its incident.
        if progressed && self.tap_history.back().is_some_and(|tap| {
            tap.0 != scene || self.last_semantic.is_some_and(|(previous, _)| previous == scene)
        }) {
            self.clear_loop();
        }
        if known {
            self.last_semantic = Some(key);
        }
        if progressed || gap_jump {
            self.semantic_since_ms = Some(now_ms);
        } else {
            self.semantic_since_ms.get_or_insert(now_ms);
        }
        if self.consecutive_relaunches > 0
            && progressed
            && matches!(scene, SceneId::Home | SceneId::CultivationLobby)
            && self.last_relaunch_ms.is_some_and(|t| now_ms.saturating_sub(t) >= 10_000)
        {
            self.consecutive_relaunches = 0;
            self.emulator.note_recovered();
        }
        let frozen = self
            .freeze_since_ms
            .is_some_and(|since| now_ms.saturating_sub(since) >= FREEZE_THRESHOLD_MS);
        let in_race_anim = matches!(scene, SceneId::RaceEntry | SceneId::RaceResult)
            || (scene == SceneId::Unknown
                && matches!(self.last_semantic, Some((SceneId::RaceEntry | SceneId::RaceResult, _))));
        let semantic_limit = if in_race_anim { RACE_ANIMATION_THRESHOLD_MS } else { FREEZE_THRESHOLD_MS };
        let semantic_stalled = turn_revision.is_some()
            && self
                .semantic_since_ms
                .is_some_and(|since| now_ms.saturating_sub(since) >= semantic_limit);
        let what = if self.loop_triggered { "repeated tap" } else if frozen { "still picture" } else { "no progress" };
        let stalled = frozen || semantic_stalled || self.loop_triggered;
        if stalled {
            self.stall = Some((what, self.previous_scene()));
        }
        stalled
    }

    pub(crate) fn on_ops_decision(&mut self, ops_label: Option<&str>) {
        if matches!(
            ops_label,
            Some(
                "ScheduledBreak"
                    | "IdleSleep"
                    | "WaitForUpdate"
                    | "AccountTakeoverPaused"
            )
        ) {
            self.reset_freeze();
        }
    }

    pub(crate) fn note_tap(&mut self, scene: SceneId, x: i32, y: i32, now_ms: u64) {
        let now_ms = elapsed_ms(self.bound_since, now_ms);
        while let Some(&(_, _, _, ts)) = self.tap_history.front() {
            if now_ms.saturating_sub(ts) > LOOP_WINDOW_MS {
                self.tap_history.pop_front();
            } else {
                break;
            }
        }
        let bucket = (scene, x.div_euclid(24), y.div_euclid(24));
        self.tap_history.push_back((bucket.0, bucket.1, bucket.2, now_ms));
        let count = self
            .tap_history
            .iter()
            .filter(|&&(s, bx, by, _)| (s, bx, by) == bucket)
            .count();
        if count >= LOOP_TAP_THRESHOLD {
            self.loop_triggered = true;
        }
    }

    #[cfg(test)]
    pub(super) fn end_cooldown(&mut self) { self.last_relaunch_ms = None; }

    #[cfg(test)]
    pub(crate) fn use_injected_time(&mut self) { self.bound_since = None; }

    fn relaunch_allowed(&self, now_ms: u64) -> Result<bool, &'static str> {
        if self.consecutive_relaunches >= MAX_CONSECUTIVE_RELAUNCHES {
            return Err("consecutive relaunch limit reached");
        }
        if self
            .last_relaunch_ms
            .is_some_and(|t| now_ms.saturating_sub(t) < RELAUNCH_COOLDOWN_MS)
        {
            return Ok(false);
        }
        Ok(true)
    }

    pub(crate) fn take_relaunch_allowed(&mut self, now_ms: u64) -> Result<bool, &'static str> {
        let now_ms = elapsed_ms(self.bound_since, now_ms);
        if !self.relaunch_allowed(now_ms)? {
            return Ok(false);
        }
        self.last_relaunch_ms = Some(now_ms);
        self.consecutive_relaunches += 1;
        self.reset_freeze();
        Ok(true)
    }

    /// The device answered the restart command. A failed one restarted nothing.
    pub(super) fn note_relaunched(&mut self, sent: bool) {
        self.stops.note_restart(self.last_turn, sent);
        self.emulator.note_relaunched(sent);
    }

    pub(crate) fn observe_ops_frame(
        &mut self,
        running: bool,
        frame: &Frame,
        scene: SceneId,
        game: Option<&crate::CommittedSnapshot>,
        downloading: bool,
        now_ms: u64,
    ) -> bool {
        // frame_step serializes the snapshot lease with handoff through dispatch.
        if !running || game.is_some_and(|g| g.input_lease != InputLease::Auto) {
            self.reset_freeze();
            return false;
        }
        if self.missing_package_frame.take() == Some(PackageNotForeground(frame.frame_id)) {
            self.stall = Some((NOT_OPEN, None));
            return true;
        }
        self.emulator.note_page(scene, downloading);
        let revision = game.map(|g| {
            self.note_turn(&g.identity.run_id, g.turn);
            (g.turn, g.input_rev)
        });
        self.observe_frame_semantic(frame, scene, revision, downloading, now_ms)
    }
}

pub(super) fn relaunch_outcome(
    rt: &crate::runtime_parity::state::RuntimeController,
    now_ms: u64,
) -> super::dispatch::FrameOutcome {
    let allowed = match rt.recovery.app_target {
        AppTarget::Unbound => Err("relaunch requires a connected app"),
        AppTarget::UnsupportedClone(index) => return super::dispatch::FrameOutcome::simple(
            None, uma_core::ActionIntent::Stop {
                reason: format!("Cannot relaunch app_cloned_index={index}. App control only supports primary profile 0.")
            }, None,
        ),
        AppTarget::Connected => rt.recovery.relaunch_allowed(elapsed_ms(rt.recovery.bound_since, now_ms)),
    };
    match allowed {
        // An empty package delegates to the bound session, never a regional default.
        Ok(true) => super::dispatch::FrameOutcome::relaunch(
            "",
            "relaunch frozen or looping game",
        ),
        Ok(false) => super::dispatch::FrameOutcome::wait("relaunch cooldown active"),
        Err(reason) => super::dispatch::FrameOutcome::simple(
            None,
            uma_core::ActionIntent::Stop { reason: reason.into() },
            None,
        ),
    }
}

#[cfg(test)]
#[path = "../../tests/p1a/recovery.rs"]
mod p1a_recovery;
#[cfg(test)]
pub(crate) use p1a_recovery::RecoveryDevice;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use uma_core::PixelFormat;

    pub(super) fn frame_fill(id: u64, fill: u8) -> Frame {
        Frame {
            frame_id: id,
            width: 180,
            height: 320,
            format: PixelFormat::Rgba8,
            captured_at_ms: id,
            bytes: Arc::from(vec![fill; 180 * 320 * 4]),
        }
    }

    #[test]
    fn freeze_click_loop_downloading_exemption_and_relaunch_limits_hold() {
        let mut mon = RecoveryMonitor::default();
        let f1 = frame_fill(1, 10);
        assert!(!mon.observe_frame(&f1, SceneId::Training, false, 1_000));
        assert!(!mon.observe_frame(&f1, SceneId::Training, false, 90_999));
        // A confirmed successor after loading starts a fresh observation interval.
        assert!(!mon.observe_frame(&f1, SceneId::Training, true, 92_000));
        assert!(!mon.observe_frame(&f1, SceneId::Training, false, 92_000));
        assert!(!mon.observe_frame(&f1, SceneId::Training, false, 181_999));
        assert!(mon.observe_frame(&f1, SceneId::Training, false, 182_000));

        assert_eq!(mon.take_relaunch_allowed(182_000), Ok(true));
        assert_eq!(mon.take_relaunch_allowed(226_999), Ok(false));

        for i in 0..25u64 {
            mon.note_tap(SceneId::RaceEntry, 360, 1100, 230_000 + i * 500);
        }
        assert!(mon.observe_frame(&frame_fill(2, 20), SceneId::RaceEntry, false, 245_000));
        assert_eq!(mon.take_relaunch_allowed(245_000), Ok(true));
        assert_eq!(mon.take_relaunch_allowed(300_000), Ok(true));
        assert!(mon.take_relaunch_allowed(360_000).is_err());

        mon.note_turn("run", 12);
        assert_eq!(mon.take_relaunch_allowed(360_000), Ok(true));

        // ScheduledBreak pause resets freeze clock across multi-hour breaks.
        assert!(!mon.observe_frame(&f1, SceneId::ClubMembers, false, 1_000_000));
        mon.on_ops_decision(Some("ScheduledBreak"));
        assert!(!mon.observe_frame(&f1, SceneId::ClubMembers, false, 15_000_000));
    }

    #[test]
    fn semantic_stall_triggers_when_frame_animates_without_state_progress() {
        let mut mon = RecoveryMonitor::default();
        let mut comm = crate::StateCommitter::new("vm2", uma_core::StateSource::Vision);
        let mut prop = crate::runtime_tests::proposal("r-sem");
        prop.scene = SceneId::Training;
        prop.turn = 5;
        prop.input_rev = 1;
        let g1 = comm.commit(prop.clone()).unwrap();

        assert!(!mon.observe_ops_frame(true, &frame_fill(1, 10), SceneId::Training, Some(&g1), false, 1_000));
        // Frame pixels keep changing every step, but (scene, turn, input_rev) stays flat.
        assert!(!mon.observe_ops_frame(true, &frame_fill(2, 20), SceneId::Training, Some(&g1), false, 45_000));
        assert!(!mon.observe_ops_frame(true, &frame_fill(3, 30), SceneId::Training, Some(&g1), false, 90_999));
        assert!(mon.observe_ops_frame(true, &frame_fill(4, 40), SceneId::Training, Some(&g1), false, 91_000));

        // Bumping input_rev (e.g., same-turn UAF consultation or swept tile) resets the semantic clock.
        prop.input_rev = 2;
        let g2 = comm.commit(prop).unwrap();
        assert!(!mon.observe_ops_frame(true, &frame_fill(5, 50), SceneId::Training, Some(&g2), false, 92_000));
        assert!(!mon.observe_ops_frame(true, &frame_fill(6, 60), SceneId::Training, Some(&g2), false, 181_999));
        assert!(mon.observe_ops_frame(true, &frame_fill(7, 70), SceneId::Training, Some(&g2), false, 182_000));

        // Active SkillPurchase swipes that change pixels extend semantic stall; no-op swipes still stall at 90s.
        let mut s_mon = RecoveryMonitor::default();
        assert!(!s_mon.observe_ops_frame(true, &frame_fill(1, 10), SceneId::SkillPurchase, Some(&g1), false, 1_000));
        s_mon.note_swipe(1_000);
        assert!(!s_mon.observe_ops_frame(true, &frame_fill(2, 20), SceneId::SkillPurchase, Some(&g1), false, 60_000));
        s_mon.note_swipe(60_000);
        assert!(!s_mon.observe_ops_frame(true, &frame_fill(3, 30), SceneId::SkillPurchase, Some(&g1), false, 120_000));
        // Repeated swipe without pixel change does not reset semantic_since_ms (still anchored at 149_000).
        s_mon.note_swipe(149_000);
        s_mon.note_swipe(149_500);
        assert!(s_mon.observe_ops_frame(true, &frame_fill(4, 30), SceneId::SkillPurchase, Some(&g1), false, 239_000));

        // Unskipped race animations survive 150s when animating, freeze at 90s if static, and cap at 240s.
        let mut r_mon = RecoveryMonitor::default();
        assert!(!r_mon.observe_ops_frame(true, &frame_fill(1, 1), SceneId::RaceEntry, Some(&g1), false, 1_000));
        assert!(!r_mon.observe_ops_frame(true, &frame_fill(2, 2), SceneId::Unknown, Some(&g1), false, 2_000));
        assert!(!r_mon.observe_ops_frame(true, &frame_fill(3, 3), SceneId::Unknown, Some(&g1), false, 80_000));
        assert!(!r_mon.observe_ops_frame(true, &frame_fill(4, 4), SceneId::Unknown, Some(&g1), false, 150_000));
        assert!(!r_mon.observe_ops_frame(true, &frame_fill(5, 5), SceneId::Unknown, Some(&g1), false, 220_000));
        assert!(r_mon.observe_ops_frame(true, &frame_fill(6, 6), SceneId::Unknown, Some(&g1), false, 242_000));
        let mut rf_mon = RecoveryMonitor::default();
        assert!(!rf_mon.observe_ops_frame(true, &frame_fill(1, 9), SceneId::RaceResult, Some(&g1), false, 1_000));
        assert!(rf_mon.observe_ops_frame(true, &frame_fill(2, 9), SceneId::RaceResult, Some(&g1), false, 91_000));
    }
}
