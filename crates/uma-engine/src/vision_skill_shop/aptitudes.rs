//! The status modal belongs to the current visit, even while it obscures the shop.
use super::{
    AptitudePeekGate, AptitudeTracker, ShopPhase, ShopContext, TraineeStatus, VisionSkillShopController,
    tap_act, wait_act,
};
use crate::{CommittedSnapshot, ObservedControls, ScenarioContext};
use uma_core::{ActionIntent, AptitudeProvenance};

impl VisionSkillShopController {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn inspect_aptitudes(
        &mut self,
        game: &CommittedSnapshot,
        ctx: &ScenarioContext<'_>,
        controls: &ObservedControls,
        track: &mut ShopContext,
        tracker: &mut AptitudeTracker,
        gate: &mut AptitudePeekGate,
        status: Option<&TraineeStatus>,
    ) -> Option<ActionIntent> {
        self.seen_ms = ctx.now_ms;
        let shop = controls.skill_shop.as_ref();
        if let ShopPhase::InspectingAptitudes { awaiting_close } = self.phase {
            if self.last_sent_frame.is_some_and(|sent| ctx.screen.frame_id <= sent) {
                return Some(wait_act("await trainee status settlement"));
            }
            if awaiting_close {
                if let Some(pt) = status.and_then(|s| s.close_button).filter(|_| self.unanswered()) {
                    return Some(tap_act(pt, "close trainee status modal"));
                }
                if status.is_some() || shop.is_none() {
                    return Some(wait_act("await skill shop after trainee status"));
                }
                self.phase = ShopPhase::default();
            } else {
                let Some(status) = status else {
                    if let Some(pt) = shop.and_then(|s| s.status_tap).filter(|_| self.unanswered()) {
                        return Some(tap_act(pt, "open trainee status for aptitudes"));
                    }
                    return Some(wait_act("await trainee status modal"));
                };
                tracker.record_visual(
                    &game.identity,
                    game.turn,
                    track.observed_trainee_id,
                    AptitudeProvenance::VisualStatusPanel,
                    status.grades,
                );
                let Some(pt) = status.close_button else {
                    return Some(wait_act("await trainee status close button"));
                };
                self.phase = ShopPhase::InspectingAptitudes { awaiting_close: true };
                return Some(tap_act(pt, "close trainee status modal"));
            }
        }
        let shop = shop?;
        if matches!(self.phase, ShopPhase::RewindingToTop { .. })
            && !ctx.awaiting_receipt
            && shop.confirm_tap.is_none()
            && track.aptitudes.surface.is_none()
            && let Some(pt) = shop.status_tap
            && gate.try_begin(&game.identity.run_id, game.turn, self.visit_seq)
        {
            self.phase = ShopPhase::InspectingAptitudes { awaiting_close: false };
            return Some(tap_act(pt, "open trainee status for aptitudes"));
        }
        None
    }
}
