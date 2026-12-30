use super::state::{RuntimeController, RuntimeViews};
use crate::{ControlError, EngineService, SessionRunStatus};
use std::sync::RwLock;

impl RuntimeController {
    pub(crate) fn end_follow(&mut self, views: &RwLock<RuntimeViews>) {
        if self.follow.take().is_some() {
            self.vision_tracker.trace_event("follow_off");
            self.vision_tracker.end_by_hand();
            self.vision_tracker.passive.leave_shop();
            let mut views = views.write().expect("runtime views poisoned");
            views.follow = None;
            views.follow_advice = None;
            views.latest_skill_plan = None;
            views.vision_parity = None;
        }
    }
}

impl EngineService {
    pub fn set_follow_enabled(&self, enabled: bool) -> Result<(), ControlError> {
        let _step = self.frame_step.lock().expect("frame step poisoned");
        let _device = self
            .reserve_device()
            .map_err(|_| ControlError::DeviceBusy)?;
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        let mut status = self.run_status.write().expect("run status poisoned");
        if !matches!(*status, SessionRunStatus::Idle | SessionRunStatus::Complete)
            || rt.daily.is_some()
            || rt.standalone.is_some()
        {
            return Err(ControlError::SessionConflict);
        }
        if !self
            .capture_state
            .read()
            .expect("capture state poisoned")
            .connected
        {
            return Err(ControlError::DeviceUnavailable);
        }
        if rt.follow.is_some() == enabled {
            return Ok(());
        }
        rt.invalidate_selections();
        if enabled {
            rt.vision_tracker.trace_event("follow_on");
            *status = SessionRunStatus::Idle;
            rt.follow = Some(Default::default());
            // Another career may have been started while nobody was looking.
            rt.vision_tracker.uaf.deck_seen = false;
            rt.vision_tracker.uaf.deck_attempts = 0;
            let mut views = self.runtime_views.write().expect("runtime views poisoned");
            views.follow = Some(Default::default());
            views.latest_skill_plan = None;
            views.latest_flow_intent = None;
            views.vision_parity = None;
        } else {
            rt.end_follow(&self.runtime_views);
        }
        self.notify_state_change();
        Ok(())
    }
}
