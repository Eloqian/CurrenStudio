//! After a swap only the training that was chosen with it is looked at again.
use super::*;
use crate::runtime_parity::state::RuntimeController;
use crate::vision_sweep::SweepAction;
use uma_core::ActionIntent;

/// `None` once the training has been read, so that it can be started.
pub(super) fn fulfil(
    rt: &mut RuntimeController, ctx: &ScenarioContext<'_>, controls: &ObservedControls, now_ms: u64, slot: usize,
) -> Option<ActionIntent> {
    let refs = crate::PartnerReferences {
        cards: rt.card_db.as_ref(), portraits: rt.partner_index.as_deref(), deck_seen: rt.vision_tracker.uaf.deck_seen,
    };
    let open = rt.vision_tracker.bundle.as_ref()?.target_mask;
    let only = open & (1 << slot);
    if only == 0 {
        return Some(start_over(rt));
    }
    // The sweeper owns the preview taps, for one training as for all five.
    rt.vision_tracker.bundle.as_mut()?.target_mask = only;
    let (action, progress) = rt.vision_sweeper.step(
        ctx.game, ctx.screen.scene, ctx.screen.frame_id, now_ms, controls, &mut rt.vision_tracker, refs,
    );
    let action = match action {
        SweepAction::Done => None,
        SweepAction::Wait(reason) => Some(crate::scenarios::wait(reason)),
        SweepAction::Stuck => Some(start_over(rt)),
        SweepAction::Tap(tap) => {
            rt.burst.begin(&tap, &rt.vision_tracker, now_ms);
            Some(tap)
        }
    };
    if let Some(b) = rt.vision_tracker.bundle.as_mut() {
        b.target_mask = open;
        b.sweep_complete = b.swept_mask & open == open;
    }
    if progress {
        rt.router.note_sweep_progress(now_ms);
    }
    action
}

/// The training cannot be started as chosen. All of them are read and compared again.
fn start_over(rt: &mut RuntimeController) -> ActionIntent {
    rt.router.uaf.reset();
    rt.vision_sweeper.reset();
    crate::scenarios::wait("read all trainings after the swap")
}
