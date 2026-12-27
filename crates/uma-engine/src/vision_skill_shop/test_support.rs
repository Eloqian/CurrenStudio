use super::*;

impl ShopContext {
    pub(crate) fn breeding_fixture() -> Self {
        static PRIORS: std::sync::OnceLock<std::sync::Arc<uma_brain::BreederPriors>> = std::sync::OnceLock::new();
        let priors = PRIORS.get_or_init(|| crate::load_breeder_priors(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/models"),
        ).unwrap());
        Self::for_live_runtime(Some(priors))
    }
}

impl VisionSkillShopController {
    /// The list has already been read again as often as allowed.
    pub(super) fn last_attempt() -> Self {
        Self { start_overs: super::state::MAX_START_OVERS, ..Default::default() }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn decide(
        &mut self,
        frame: &Frame,
        mapper: &ViewportMapper,
        game: &CommittedSnapshot,
        frame_id: u64,
        shop: &ObservedSkillShop,
        catalog: Option<&GameCatalog>,
        prefs: &SkillPrefConfig,
        awaiting_receipt: bool,
    ) -> (ActionIntent, bool) {
        self.decide_with_track(
            frame,
            mapper,
            game,
            frame_id,
            shop,
            catalog,
            prefs,
            awaiting_receipt,
            ShopContext::breeding_fixture(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn drive(
        &mut self,
        frame: &Frame,
        mapper: &ViewportMapper,
        g: &CommittedSnapshot,
        router: &mut crate::ScenarioRouter,
        ctx: &crate::ScenarioContext<'_>,
        controls: &crate::ObservedControls,
        catalog: Option<&GameCatalog>,
        now_ms: u64,
    ) -> Option<(ActionIntent, crate::StallReport)> {
        self.drive_with_track(
            frame,
            mapper,
            g,
            router,
            ctx,
            controls,
            catalog,
            ShopContext::breeding_fixture(),
            now_ms,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn drive_with_track(
        &mut self,
        frame: &Frame,
        mapper: &ViewportMapper,
        g: &CommittedSnapshot,
        router: &mut crate::ScenarioRouter,
        ctx: &crate::ScenarioContext<'_>,
        controls: &crate::ObservedControls,
        catalog: Option<&GameCatalog>,
        track_ctx: ShopContext,
        now_ms: u64,
    ) -> Option<(ActionIntent, crate::StallReport)> {
        self.drive_with_aptitudes(
            frame, mapper, g, router, ctx, controls, catalog, track_ctx, now_ms, None, None, None,
        )
    }

}
