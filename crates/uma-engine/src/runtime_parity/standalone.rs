use crate::flow::Point;
use crate::parity_ops::*;
use crate::{EngineService, SessionRunStatus};
use std::sync::Arc;
use uma_core::{
    ActionIntent, SceneId,
};

mod club;
pub use club::ClubAuditReport;
use club::ClubSession;

/// Controls and results read from this frame, never reused on a later frame.
#[derive(Clone, Default)]
pub struct StandaloneObservation {
    pub club_id: Option<String>,
    pub story_complete: bool,
    pub skip_story: Option<Point>,
    pub members: Vec<(String, u64)>,
    pub next_members: Option<ScrollGesture>,
    pub last_members_page: bool,
}

pub(crate) enum StandaloneFlow {
    Story(AutoStoryReadFlow),
    Club(ClubSession),
}

impl StandaloneFlow {
    pub fn decide(
        &mut self,
        s: SceneId,
        o: &StandaloneObservation,
        advance: Option<Point>,
        account: Option<&str>,
        now_ms: u64,
    ) -> ActionIntent {
        match self {
            Self::Story(f) => f.decide(s, o.story_complete, advance, o.skip_story),
            Self::Club(f) => f.decide(s, o, account, now_ms),
        }
    }

}

impl super::state::RuntimeController {
    pub(crate) fn detach_standalone(&mut self, views: &std::sync::RwLock<super::state::RuntimeViews>) {
        self.standalone = None;
        self.parity.clear_standalone();
        views.write().expect("runtime views poisoned").active_tool = None;
    }
}

impl EngineService {
    pub fn club_audit_report(&self) -> Option<Arc<ClubAuditReport>> {
        self.runtime_views
            .read()
            .expect("runtime views poisoned")
            .club_audit_report
            .clone()
    }

    pub fn control_tool(&self, tool: &str) -> Result<(), String> {
        let _step = self.frame_step.lock().expect("frame step poisoned");
        let full_cfg = self.config_snapshot();
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        let mut status = self.run_status.write().expect("run status poisoned");
        if tool == "stop" {
            if rt.standalone.is_some() || status.standalone_revoked() {
                rt.invalidate_selections();
                rt.detach_standalone(&self.runtime_views);
                *status = SessionRunStatus::Idle;
                self.notify_state_change();
            }
            return Ok(());
        }
        let _device = self.reserve_device()?;
        rt.check_text_recognition()?;
        self.check_new_mode(&status, &full_cfg.ops, false)?;
        let flow = match tool {
            "story" => StandaloneFlow::Story(AutoStoryReadFlow::default()),
            "club_audit" => StandaloneFlow::Club(ClubSession::new(
                rt.config_path.as_deref(),
                self.club_audit_report(),
            )),
            _ => return Err(format!("unknown standalone tool: {tool}")),
        };
        rt.invalidate_selections();
        rt.daily = None;
        rt.end_follow(&self.runtime_views);
        rt.standalone = Some(flow);
        rt.parity.start_standalone(tool);
        rt.ops.start_work();
        rt.recovery.start_work();
        *status = SessionRunStatus::Running;
        self.runtime_views
            .write()
            .expect("runtime views poisoned")
            .active_tool = Some(tool.into());
        self.notify_state_change();
        Ok(())
    }

    pub fn last_run_summary(&self) -> Option<String> {
        self.runtime
            .lock()
            .expect("runtime mutex poisoned")
            .parity
            .last_run_summary
            .clone()
    }

}

#[cfg(test)]
mod tests;
