//! Reversible input only. Observation can run before OCR, but debounce and
//! execution acknowledgements belong to the serialized frame bridge.
use crate::runtime_parity::state::RuntimeController;
use uma_core::{ActionIntent, AppConfig, SceneId};
use uma_vision::{ShortenState, SkipSpeedState, chrome::ChromeFacts};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Control {
    Speed(SkipSpeedState),
    Shorten,
    Cutscene,
    Dialogue(Option<u64>),
}

#[derive(Clone, Copy)]
pub(crate) struct Candidate {
    control: Control,
    tap: (i32, i32),
}

impl Candidate {
    pub(crate) fn bypass_ocr(self, hint: SceneId) -> bool {
        matches!(self.control, Control::Speed(_))
            || (hint == SceneId::Unknown && matches!(self.control, Control::Shorten | Control::Cutscene))
    }

    pub(crate) fn verify_bubble(
        mut self,
        mapper: &uma_core::ViewportMapper,
        boxes: Option<&[uma_vision::OcrTextBox]>,
    ) -> Option<Self> {
        use uma_vision::chrome::playback::dialogue_page;
        if let Control::Dialogue(page) = &mut self.control {
            *page = Some(dialogue_page(mapper, boxes?)?);
        }
        Some(self)
    }
}

#[derive(Default)]
pub(crate) struct CareerPlaybackController {
    launched_from_prep_confirm: bool,
    last_id: Option<u64>,
    seen: Option<Control>,
    // Counts only accepted taps on an unchanged pill.
    pending: Option<(Control, u8)>,
    sent_ms: Option<u64>,
}

impl RuntimeController {
    pub(crate) fn owns_career_navigation(&self, cfg: &AppConfig, awaiting_receipt: bool) -> bool {
        !awaiting_receipt
            && !self.vision_tracker.is_pending_rewind()
            && self.daily.is_none()
            && self.detached_daily.is_none()
            && self.standalone.is_none()
            && self.parity.pending_return.is_none()
            && self.router.official_auto().leaves_playback(cfg.parity.official_auto)
            && !self.universal_loading
    }
}

impl CareerPlaybackController {
    pub(crate) fn observe_scene(&mut self, scene: SceneId) {
        match scene {
            SceneId::PrepConfirm => self.launched_from_prep_confirm = true,
            SceneId::TitleStart | SceneId::Home => *self = Self::default(),
            SceneId::CultivationLobby | SceneId::Training => {
                self.launched_from_prep_confirm = false;
                self.pending = None;
            }
            _ => {}
        }
    }

    pub(crate) fn classify(
        &self,
        facts: &ChromeFacts,
        hint: SceneId,
        prior: Option<SceneId>,
        shorten: bool,
    ) -> Option<Candidate> {
        use SceneId::*;
        if !matches!(
            hint,
            Unknown
                | CultivationLobby
                | Training
                | EventChoice
                | RaceEntry
                | Outing
                | Inheritance
        ) {
            return None;
        }
        let (control, tap) = if let Some(bar) = facts.clear_career_bar() {
            match bar.skip? {
                state @ (SkipSpeedState::Off | SkipSpeedState::OneX) => (Control::Speed(state), bar.skip_tap?),
                SkipSpeedState::TwoX if shorten && bar.shorten == Some(ShortenState::Off) => {
                    (Control::Shorten, bar.shorten_tap?)
                }
                SkipSpeedState::TwoX if hint == Unknown => (Control::Dialogue(None), facts.dialogue_bubble?),
                _ => return None,
            }
        } else {
            if hint != Unknown
                || facts.modal_header.is_some()
                || matches!(prior, Some(StartupLogo | TitleStart | Home | PrepScenario | PrepTrainee | PrepLegacy))
                || (prior == Some(PrepDeck) && !self.launched_from_prep_confirm)
            {
                return None;
            }
            match (facts.dialogue_bubble, facts.cutscene_skip) {
                // Inheritance dims the bar. Its lines scroll, so only the lit
                // advance marker identifies every page.
                (Some(tap), None) => (Control::Dialogue(None), tap),
                (None, Some(tap)) => (Control::Cutscene, tap),
                _ => return None,
            }
        };
        if self.pending == Some((control, 3)) {
            return None;
        }
        Some(Candidate { control, tap })
    }

    /// Consume a fresh observation even on vetoed frames, breaking the streak.
    pub(crate) fn sample(
        &mut self,
        id: u64,
        now_ms: u64,
        facts: &ChromeFacts,
        candidate: Option<Candidate>,
    ) -> Option<ActionIntent> {
        if self.last_id.is_some_and(|last| id <= last) {
            return None;
        }
        self.last_id = Some(id);
        if let Some((pending, _)) = self.pending
            && let Some(bar) = facts.clear_career_bar()
        {
            let changed = match pending {
                Control::Speed(before) => bar.skip.is_some_and(|speed| speed != before),
                Control::Shorten => bar.shorten == Some(ShortenState::On),
                _ => false,
            };
            if changed {
                self.pending = None;
            }
        }
        let previous = self.seen;
        self.seen = candidate.map(|c| c.control);
        let Candidate { control, tap: (x, y) } = candidate?;
        if let Control::Dialogue(page) = control
            && (page.is_none() || self.pending == Some((control, 1)))
        {
            return None;
        }
        // Reconfirm unchanged pixels twice after a dispatch. Give the game time
        // to redraw before concluding the contact was dropped.
        let retry = self.pending.is_some_and(|(sent, _)| sent == control);
        let cooldown = match control {
            Control::Dialogue(_) | Control::Cutscene => 350,
            _ if retry => 800,
            _ => 0,
        };
        if previous != Some(control) || self.sent_ms.is_some_and(|t| now_ms.saturating_sub(t) < cooldown) {
            return Some(ActionIntent::Wait { ms: 0, reason: "await playback transition".into() });
        }
        let reason = match control {
            Control::Speed(_) => "enable 2x skip",
            Control::Shorten => "enable shorten mode",
            Control::Cutscene => "skip career cutscene",
            Control::Dialogue(_) => "advance career dialogue",
        };
        Some(ActionIntent::Tap { x, y, reason: reason.into() })
    }

    pub(crate) fn note_dispatched(&mut self, now_ms: u64) {
        self.sent_ms = Some(now_ms);
        if let Some(control @ (Control::Speed(_) | Control::Shorten | Control::Dialogue(_))) = self.seen.take() {
            let attempts = self.pending.filter(|(sent, _)| *sent == control).map_or(1, |(_, n)| n + 1);
            self.pending = Some((control, attempts));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SkipSpeedState::*;
    use uma_vision::chrome::{CareerBarChrome, ModalHeaderHit, ModalHeaderKind};

    fn bar(skip: SkipSpeedState, shorten: Option<ShortenState>) -> ChromeFacts {
        ChromeFacts {
            career_bar: Some(CareerBarChrome {
                active_log_menu: true,
                menu_tap: Some((90, 90)),
                skip: Some(skip),
                skip_tap: Some((10, 20)),
                shorten,
                shorten_tap: Some((30, 40)),
            }),
            dialogue_bubble: Some((50, 60)),
            ..Default::default()
        }
    }

    fn step(c: &mut CareerPlaybackController, facts: ChromeFacts, id: u64, ms: u64) -> Option<String> {
        let mut candidate = c.classify(&facts, SceneId::Unknown, None, true);
        if let Some(Candidate { control: control @ Control::Dialogue(_), .. }) = &mut candidate {
            *control = Control::Dialogue(Some(1));
        }
        if let Some(ActionIntent::Tap { reason, .. }) = c.sample(id, ms, &facts, candidate) {
            c.note_dispatched(ms);
            return Some(reason);
        }
        None
    }

    #[test]
    fn speed_requires_new_frames_and_unchanged_pills_stop_after_two_retries() {
        let mut c = CareerPlaybackController::default();
        let off = bar(Off, None);
        assert_eq!(step(&mut c, off, 1, 0), None);
        assert_eq!(step(&mut c, off, 1, 90), None);
        assert_eq!(step(&mut c, off, 2, 100).as_deref(), Some("enable 2x skip"));
        assert_eq!(step(&mut c, off, 3, 200), None);
        assert_eq!(step(&mut c, off, 4, 899), None);
        assert_eq!(step(&mut c, off, 5, 900).as_deref(), Some("enable 2x skip"));
        assert_eq!(step(&mut c, off, 6, 1800), None);
        assert_eq!(step(&mut c, off, 7, 1900).as_deref(), Some("enable 2x skip"));
        for id in 8..12 {
            assert_eq!(step(&mut c, off, id, id * 1000), None);
        }
        let one = bar(OneX, Some(ShortenState::Off));
        assert_eq!(step(&mut c, one, 12, 12000), None);
        assert_eq!(step(&mut c, one, 13, 12100).as_deref(), Some("enable 2x skip"));
        let two = bar(TwoX, Some(ShortenState::Off));
        assert_eq!(step(&mut c, two, 14, 12450), None);
        assert_eq!(step(&mut c, two, 15, 12500).as_deref(), Some("enable shorten mode"));
        let done = bar(TwoX, Some(ShortenState::On));
        assert_eq!(step(&mut c, done, 16, 12600), None);
        assert_eq!(step(&mut c, done, 17, 12849), None);
        assert_eq!(step(&mut c, done, 18, 12850).as_deref(), Some("advance career dialogue"));
        for id in 19..=22 {
            assert_eq!(step(&mut c, done, id, id * 1000), None);
        }
    }

    #[test]
    fn settled_career_page_rearms_exhausted_toggle() {
        for scene in [SceneId::CultivationLobby, SceneId::Training] {
            let mut c = CareerPlaybackController::default();
            let off = bar(Off, None);
            for id in 1..=6 {
                assert_eq!(step(&mut c, off, id, id * 1000).is_some(), id % 2 == 0);
            }
            assert!(c.classify(&off, scene, None, false).is_none());
            c.observe_scene(scene);
            assert_eq!(step(&mut c, off, 7, 7000), None);
            assert_eq!(step(&mut c, off, 8, 8000).as_deref(), Some("enable 2x skip"));
        }
    }

    #[test]
    fn only_unknown_accepts_bubbles_or_cutscenes_and_prep_deck_needs_launch() {
        use SceneId::*;
        let mut c = CareerPlaybackController::default();
        let cut = ChromeFacts { cutscene_skip: Some((40, 70)), ..Default::default() };
        for hint in
            [Home, TitleStart, Training, CultivationLobby, EventChoice, RaceEntry, SkillPurchase, PrepConfirm]
        {
            assert!(c.classify(&cut, hint, None, true).is_none());
            assert!(c.classify(&bar(TwoX, None), hint, None, false).is_none());
        }
        for scene in [StartupLogo, Home, TitleStart, PrepScenario, PrepTrainee, PrepLegacy, PrepDeck] {
            assert!(c.classify(&cut, Unknown, Some(scene), true).is_none());
        }
        c.observe_scene(PrepConfirm);
        assert!(c.classify(&cut, Unknown, Some(PrepDeck), true).is_some());
        c.observe_scene(Training);
        assert!(c.classify(&cut, Unknown, Some(PrepDeck), true).is_none());
        for hint in [CultivationLobby, Training, EventChoice] {
            assert!(c.classify(&bar(Off, None), hint, None, false).is_some());
            assert!(c.classify(&bar(TwoX, Some(ShortenState::Off)), hint, None, false).is_none());
        }
        let mut covered = bar(Off, None);
        covered.modal_header =
            Some(ModalHeaderHit { kind: ModalHeaderKind::UmaGreen, top_norm: 0.30, bottom_norm: 0.34 });
        assert_eq!(step(&mut c, cut, 1, 0), None);
        assert_eq!(step(&mut c, covered, 2, 100), None);
        assert_eq!(step(&mut c, cut, 3, 200), None);
        assert_eq!(step(&mut c, cut, 4, 300).as_deref(), Some("skip career cutscene"));
    }

    #[test]
    fn receipts_and_other_input_owners_preempt_playback() {
        let mut cfg = AppConfig::default();
        let mut rt = RuntimeController::from_config(&cfg);
        assert!(!rt.owns_career_navigation(&cfg, true));
        // The game plays that career itself, until one of its last pages is there.
        cfg.parity.official_auto = true;
        assert!(!rt.owns_career_navigation(&cfg, false));
        rt.router.official_auto_mut().observe(SceneId::SkillPurchase, None, 0);
        assert!(rt.owns_career_navigation(&cfg, false));
        for daily in [true, false] {
            let cfg = AppConfig::default();
            let svc = crate::EngineService::new(cfg.clone());
            if daily {
                svc.start_daily_suite(None).unwrap();
            } else {
                svc.control_tool("story").unwrap();
            }
            assert!(!svc.runtime.lock().unwrap().owns_career_navigation(&cfg, false));
        }
    }
}
