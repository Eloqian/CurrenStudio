use super::*;
impl RuntimeFrameBridge {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn step_tool(
        &self,
        rt: &mut RuntimeController,
        screen: &ScreenSnapshot,
        game: Option<&CommittedSnapshot>,
        controls: &crate::ObservedControls,
        parity: &ParityFrameControls,
        now_ms: u64,
    ) -> FrameOutcome {
        let intent = if !screen.stable || screen.scene == SceneId::Unknown {
            ActionIntent::Wait {
                ms: 0,
                reason: "await settled standalone scene".into(),
            }
        } else {
            let crate::runtime_parity::state::RuntimeController {
                standalone,
                parity: state,
                ..
            } = rt;
            parity_wiring::decide_standalone_with_parity(
                standalone.as_mut().unwrap(),
                screen.scene,
                &controls.standalone,
                controls.continue_button,
                parity,
                state,
                now_ms,
            )
        };
        let dec = game.map(|g| observed_decision(g, screen, &intent, "standalone"));
        if let ActionIntent::Stop { reason } = &intent
            && reason == "club fan audit complete"
            && let Some(crate::StandaloneFlow::Club(audit)) = rt.standalone.as_ref()
        {
            self.runtime_views.write().expect("runtime views poisoned").club_audit_report =
                Some(Arc::new(audit.report()));
        }
        FrameOutcome::simple(dec, intent, None)
    }
}
