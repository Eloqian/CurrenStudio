//! Reversible input only. Observation can run before OCR, but debounce and
//! execution acknowledgements belong to the serialized frame bridge.
use crate::runtime_parity::state::RuntimeController;
use uma_core::{ActionIntent, AppConfig, SceneId};
use uma_vision::{ShortenState, SkipSpeedState, chrome::ChromeFacts};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Control {
    PaddockResult,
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

const RESULT_WINDOW: std::ops::RangeInclusive<u64> = 300..=900;

#[derive(Default)]
pub(crate) struct CareerPlaybackController {
    /// The single free tap following a successful "查看结果" contact.
    result: Option<(u64, u64)>,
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

    /// The outgoing paddock can still say "连接中" for the first few frames.
    /// A transient loading frame postpones the tap. A new page revokes it.
    pub(crate) fn result_candidate(
        &mut self, frame: &uma_core::Frame, mapper: &uma_core::ViewportMapper, now_ms: u64,
        scene: SceneId, chrome: &ChromeFacts, controls: &crate::ObservedControls,
    ) -> Option<Candidate> {
        let (sent, at) = self.playback.result?;
        if frame.frame_id <= sent { return None; }
        let elapsed = now_ms.checked_sub(at)?;
        if elapsed > *RESULT_WINDOW.end() || !matches!(scene, SceneId::Unknown | SceneId::RaceEntry)
            || chrome.modal_header.is_some() || controls.alarm_button.is_some()
            || controls.race.finish_rank.is_some() || controls.race.confirmation.is_some() || controls.prep_modal.is_some()
        {
            self.playback.result = None;
            return None;
        }
        if elapsed < *RESULT_WINDOW.start() { return None; }
        // On moving frames the previous page's loading flag survives until
        // the next settled picture. Refresh that observation on this frame.
        if self.universal_loading {
            self.recognize_ocr_cached(frame);
            self.cached_ocr_frame.as_ref()?;
        }
        if let Some((_, boxes)) = self.cached_ocr_frame.as_ref()
            .filter(|(f, _)| f.frame_id == frame.frame_id && std::sync::Arc::ptr_eq(&f.bytes, &frame.bytes))
        {
            let modal = uma_vision::structural_screen::classify_modal_ocr(frame, mapper, boxes);
            if matches!(modal, Some(uma_vision::UniversalScreenHit::Loading)) { return None; }
            if modal.is_some() || uma_vision::structural_screen::has_protected_modal_text(boxes)
                || boxes.iter().any(|b| ["重新挑战", "再次挑战", "闹钟", "下一页", "获得道具", "确认", "取消"]
                    .iter().any(|word| b.text.contains(word)))
            {
                self.playback.result = None;
                return None;
            }
            self.universal_loading = false;
        }
        let area = mapper.stage;
        let tap = ((area.x + area.width / 2) as i32, (area.y + area.height / 5) as i32);
        Some(Candidate { control: Control::PaddockResult, tap })
    }
}

impl CareerPlaybackController {
    pub(crate) fn note_race_contact(&mut self, screen: &uma_vision::ScreenSnapshot, intent: &ActionIntent, ms: u64) {
        self.result = (screen.scene == SceneId::RaceEntry
            && matches!(intent, ActionIntent::Tap { reason, .. } if reason == "view paddock results"))
            .then_some((screen.frame_id, ms));
    }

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
        if control != Control::PaddockResult
            && (previous != Some(control) || self.sent_ms.is_some_and(|t| now_ms.saturating_sub(t) < cooldown))
        {
            return Some(ActionIntent::Wait { ms: 0, reason: "await playback transition".into() });
        }
        let reason = match control {
            Control::PaddockResult => {
                // Spend this opportunity before dispatch: a lost acknowledgement
                // cannot prove the device missed the tap. Reading can take time.
                let (_, at) = self.result.take()?;
                if !RESULT_WINDOW.contains(&now_ms.checked_sub(at)?) { return None; }
                "advance paddock result animation"
            }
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

    #[test]
    fn a_result_tap_without_an_ack_cannot_be_retried_or_delivered_late() {
        let candidate = Some(Candidate { control: Control::PaddockResult, tap: (360, 256) });
        for (at, expected) in [(1_300, true), (1_900, true), (1_901, false)] {
            let mut player = CareerPlaybackController { result: Some((4, 1_000)), ..Default::default() };
            let facts = ChromeFacts::default();
            assert_eq!(player.sample(5, at, &facts, candidate).is_some(), expected);
            assert!(player.sample(6, at + 50, &facts, candidate).is_none());
            assert!(player.result.is_none());
        }
    }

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
