use super::{official_pages::OFFICIAL_SUBPAGE, *};

pub(crate) type CachedOcrFrame = (Frame, Arc<Vec<uma_vision::OcrTextBox>>);

fn evolution_scene(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[uma_vision::OcrTextBox],
) -> Option<(SceneId, Option<u16>)> {
    uma_vision::observe_skill_evolution(frame, mapper, boxes)?
        .is_evolution_screen()
        .then_some((SceneId::SkillEvolution, Some(0xF700)))
}

fn read_ocr(
    cache: &mut Option<CachedOcrFrame>,
    frame: &Frame,
    read: impl FnOnce() -> Option<uma_vision::ocr::OcrFrameResult>,
) -> Arc<Vec<uma_vision::OcrTextBox>> {
    // Keep the immutable allocation alive for the entire cache lifetime.
    if let Some((prev, boxes)) = cache
        && prev.frame_id == frame.frame_id
        && prev.captured_at_ms == frame.captured_at_ms
        && prev.width == frame.width && prev.height == frame.height
        && prev.format == frame.format && Arc::ptr_eq(&prev.bytes, &frame.bytes)
    {
        return Arc::clone(boxes);
    }
    *cache = None;
    let Some(result) = read().filter(|result| result.complete) else {
        return Arc::default();
    };
    let boxes = Arc::new(result.boxes);
    *cache = Some((frame.clone(), Arc::clone(&boxes)));
    boxes
}

impl RuntimeController {
    pub(crate) fn reset_scene_history(&mut self) {
        self.last_known_scene = None;
        self.playback = Default::default();
    }

    pub(crate) fn clear_ocr_cache(&mut self) {
        self.cached_ocr_frame = None;
        if let Some(ocr) = &mut self.ocr {
            ocr.clear_cache();
        }
    }

    pub(crate) fn recognize_ocr_cached(
        &mut self,
        frame: &Frame,
    ) -> Arc<Vec<uma_vision::OcrTextBox>> {
        #[cfg(test)]
        { self.ocr_requests += 1; }
        read_ocr(&mut self.cached_ocr_frame, frame, || {
            self.ocr.as_mut()?.recognize_checked(frame).ok()
        })
    }

    pub(crate) fn animation_notice(
        &mut self, frame: &Frame, mapper: &ViewportMapper,
    ) -> Option<uma_vision::UniversalScreenHit> {
        let boxes = self.recognize_ocr_cached(frame);
        uma_vision::universal_modal::system_notice(frame, mapper, &boxes)?.hit(frame, &boxes)
    }

    /// The counter of a running download, from text already read on this picture.
    pub(crate) fn download_progress(&self, frame: &Frame) -> Option<u16> {
        let (read, boxes) = self.cached_ocr_frame.as_ref()?;
        (read.frame_id == frame.frame_id && Arc::ptr_eq(&read.bytes, &frame.bytes))
            .then(|| uma_vision::universal_modal::download_progress(boxes))?
    }

    /// The fire behind the last tournament's opening never rests, so that page
    /// cannot settle. Its title and button do not move.
    pub(crate) fn is_tournament_opening(&mut self, frame: &Frame, mapper: &ViewportMapper) -> bool {
        let (Some(layout), Some(lexicon)) = (self.uaf_layout.clone(), self.uaf_lexicon.clone()) else { return false };
        let boxes = self.recognize_ocr_cached(frame);
        matches!(uma_vision::observe_uaf_prompt(frame, mapper, &layout, &lexicon, &boxes, 0.90),
            Some(uma_vision::UafPrompt::Opening(Some(_))))
    }

    /// The crane game moves too. From text already read on this picture.
    pub(crate) fn is_crane_game(&self, frame: &Frame, mapper: &ViewportMapper) -> bool {
        self.cached_ocr_frame.as_ref().is_some_and(|(read, boxes)| {
            read.frame_id == frame.frame_id && Arc::ptr_eq(&read.bytes, &frame.bytes)
                && uma_vision::structural_screen::classify_career_screen_ocr(frame, mapper, boxes)
                    .is_some_and(|(scene, _)| scene == SceneId::CraneGame)
        })
    }

    pub(crate) fn prep_header(
        &self, frame: &Frame, mapper: &ViewportMapper, boxes: &[uma_vision::OcrTextBox],
    ) -> Option<SceneId> {
        uma_vision::structural_screen::classify_prep_header_ocr(frame, mapper, boxes).or_else(|| {
            // The parents and the borrow list open the same popup.
            self.recovery.previous_scene().or(self.last_known_scene)
                .filter(|scene| matches!(scene, SceneId::PrepLegacy | SceneId::PrepDeck))
                .filter(|_| boxes.iter().any(|b| b.confident_text(0.90) == Some("显示设置")
                    && b.rect_px.y < frame.height / 10))
        })
    }

    /// The page a picture belongs to while it still moves. The scenario draws its own
    /// training page, which no reference picture knows.
    pub(crate) fn page_shown(&self, frame: &Frame, mapper: &ViewportMapper, hint: SceneId) -> SceneId {
        match self.uaf_layout.as_deref() {
            Some(layout) if hint == SceneId::Unknown
                && uma_vision::uaf_selected_training(frame, mapper, layout).is_some() => SceneId::Training,
            _ => hint,
        }
    }

    pub(crate) fn scene_hint(
        &self, frame: &Frame, mapper: &ViewportMapper, chrome: &uma_vision::chrome::ChromeFacts,
    ) -> (SceneId, Option<u16>) {
        let template = self.scene_recognizer.recognize_with_template(frame, mapper);
        if template.0 == SceneId::Unknown && self.scene_recognizer.has_references()
            && let Some((scene, tag)) = uma_vision::structural_screen::fast_scene_with_chrome(frame, mapper, chrome)
        {
            return (scene, Some(tag));
        }
        template
    }

    pub(crate) fn recognize_settled_scene(
        &mut self,
        frame: &Frame,
        mapper: &ViewportMapper,
    ) -> (SceneId, Option<u16>) {
        let chrome = uma_vision::chrome::probe_chrome(frame, mapper);
        let hint = self.scene_hint(frame, mapper, &chrome);
        self.recognize_settled_scene_with_hint(frame, mapper, hint, &chrome)
    }

    pub(crate) fn recognize_settled_scene_with_hint(
        &mut self,
        frame: &Frame,
        mapper: &ViewportMapper,
        hint: (SceneId, Option<u16>),
        chrome: &uma_vision::chrome::ChromeFacts,
    ) -> (SceneId, Option<u16>) {
        let out = self.recognize_settled_scene_inner(frame, mapper, hint, chrome);
        if out.0 != SceneId::Unknown {
            self.last_known_scene = Some(out.0);
            self.playback.observe_scene(out.0);
        }
        out
    }

    fn recognize_settled_scene_inner(
        &mut self,
        frame: &Frame,
        mapper: &ViewportMapper,
        (scene, template_id): (SceneId, Option<u16>),
        chrome: &uma_vision::chrome::ChromeFacts,
    ) -> (SceneId, Option<u16>) {
        self.universal_loading = false;
        use uma_vision::UniversalScreenHit as U;
        use uma_vision::universal_modal::{DATE_CHANGE_TAG, DOWNLOAD_TAG, FACTOR_CHOICE_TAG, GOAL_FANS_TAG, GOAL_RACE_TAG, LIMITED_SHOP_TAG, LOGIN_RECEIPT_TAG, NEWS_TAG, PASS_NOTICE_TAG, RESUME_CAREER_TAG, REWARD_ADVANCE_TAG, SKIP_CONFIRM_TAG};
        let boxes = (self.ocr.is_some() || self.cached_ocr_frame.is_some() || mapper.is_full_width_landscape())
            .then(|| self.recognize_ocr_cached(frame));
        if boxes.as_ref().is_some_and(|boxes| {
            if scene == SceneId::StaminaRecovery || self.last_known_scene == Some(SceneId::StaminaRecovery) {
                crate::vision_prep::recovery_warning(boxes).is_some()
            } else {
                crate::vision_prep::payment_dialog(frame, mapper, boxes)
            }
        })
        {
            return self.modal_scene(U::StaminaModal { tag: 5 });
        }
        let modal = boxes.as_ref().and_then(|boxes| {
            uma_vision::structural_screen::classify_modal_ocr(frame, mapper, boxes)
        });
        let daily = boxes.as_ref().filter(|_| self.daily.is_some()).and_then(|boxes| {
            let page = uma_vision::daily_cn::DailyPage { frame, mapper, boxes };
            page.scene_during(self.daily.as_ref()?.active_task().map(crate::DailyTaskKind::entry_scene))
        });
        // A daily task turns its own result pages. Every other overlay comes first.
        let modal = modal.filter(|hit| daily.is_none() || !matches!(hit, U::SafeAdvance { .. }));
        // These overlays can retain the background scene's template or rank header.
        if let Some(
            hit @ (U::Maintenance { .. } | U::ConnectionError { .. } | U::Loading
            | U::StaminaModal { .. } | U::ReturnHome { tag: 1, .. }
            | U::SafeDismiss { tag: 21 | 24 | NEWS_TAG | DATE_CHANGE_TAG | LIMITED_SHOP_TAG | LOGIN_RECEIPT_TAG | GOAL_RACE_TAG | PASS_NOTICE_TAG, .. }
            | U::SafeAdvance {
                tag: 14 | 25 | DOWNLOAD_TAG | REWARD_ADVANCE_TAG | RESUME_CAREER_TAG | FACTOR_CHOICE_TAG | GOAL_FANS_TAG,
                ..
            }
            | U::FactorConfirmAccept { .. }
            | U::FactorConfirmReroll { .. }),
        ) = modal
        {
            return self.modal_scene(hit);
        }
        if mapper.is_full_width_landscape() {
            if let Some(hit @ U::SafeAdvance { tag: SKIP_CONFIRM_TAG, .. }) = modal {
                return self.modal_scene(hit);
            }
            self.universal_close_streak = 0;
            return (SceneId::Unknown, None);
        }
        if let Some(page) = boxes.as_ref().and_then(|b| self.official_dialog(frame, mapper, b)) {
            self.universal_close_streak = 0;
            return (SceneId::SystemModal, Some(OFFICIAL_SUBPAGE + page.tag()));
        }
        let veteran = boxes.as_ref().and_then(|b| uma_vision::observe_veteran_screen(frame, mapper, b));
        if let Some(vet @ uma_vision::ObservedVeteranScreen::FullModal { .. }) = &veteran {
            self.universal_close_streak = 0;
            return (SceneId::VeteranRoster, Some(vet.subpage_tag()));
        }
        if let Some(page) = daily {
            self.universal_close_streak = 0;
            return (page, None);
        }
        if let Some(boxes) = &boxes {
            if uma_vision::factor_order_dialog(frame, mapper, boxes).is_some() {
                self.universal_close_streak = 0;
                return (SceneId::SkillPurchase, Some(0xF695));
            }
            if uma_vision::formation_modal::probe_formation_modal(frame, mapper, boxes, None).is_some() {
                self.universal_close_streak = 0;
                return (SceneId::SystemModal, Some(0xF6F2));
            }
            if uma_vision::structural_screen::probe_career_menu_modal(frame, mapper, boxes).is_some() {
                self.universal_close_streak = 0;
                return (SceneId::SystemModal, Some(0xF6F0));
            }
            if uma_vision::universal_modal::is_borrow_confirm_modal(boxes)
                || uma_vision::universal_modal::is_career_mode_select(boxes)
                || uma_vision::universal_modal::is_auto_select_legacy_modal(boxes)
            {
                self.universal_close_streak = 0;
                return (SceneId::SystemModal, None);
            }
            if let Some(page) = self.prep_header(frame, mapper, boxes) {
                self.universal_close_streak = 0;
                return (page, None);
            }
            if !uma_vision::scene::is_prep_page(scene)
                && uma_vision::aptitude_status::read_trainee_status(frame, boxes)
                .is_some_and(|status| status.close_button.is_some())
            {
                self.universal_close_streak = 0;
                return (SceneId::SystemModal, Some(0xF6B0));
            }
            if let Some(evolution) = evolution_scene(frame, mapper, boxes) {
                self.universal_close_streak = 0;
                return evolution;
            }
            if uma_vision::race_list_scan::observe_race_confirm(frame, mapper, boxes, None)
                .is_some()
            {
                self.universal_close_streak = 0;
                return (SceneId::RaceEntry, None);
            }
            if self.active_scenario == uma_core::ScenarioKind::Uaf
                && let (Some(uaf_lay), Some(uaf_lex)) =
                    (self.uaf_layout.as_deref(), self.uaf_lexicon.as_deref())
                && let Some((uaf_scene, uaf_tag)) =
                    uma_vision::probe_uaf_scene_tag(frame, mapper, uaf_lay, uaf_lex, boxes, 0.9)
            {
                self.universal_close_streak = 0;
                return (uaf_scene, Some(uaf_tag));
            }
        }
        if scene != SceneId::Unknown {
            self.universal_close_streak = 0;
            return (scene, template_id);
        }
        if let Some(boxes) = boxes {
            if uma_vision::is_race_standings(frame, &boxes) || uma_vision::is_goal_report(frame, &boxes)
                || uma_vision::scene::concert_next(frame, mapper, &boxes).is_some()
                    && uma_vision::scene::observe_settled_rank(frame, mapper, &boxes, 0.90).is_some()
            {
                self.universal_close_streak = 0;
                return (SceneId::RaceResult, None);
            }
            if uma_vision::is_race_rank_overlay(mapper, &boxes, 0.9) {
                self.universal_close_streak = 0;
                return (SceneId::RaceResult, Some(u16::MAX));
            }
            let friend_picker = boxes.iter().any(|b| {
                b.rect_px.y + b.rect_px.height / 2 <= frame.height * 16 / 100
                    && b.confident_text(0.85).is_some_and(|t| {
                        matches!(
                            t,
                            "选择好友协助卡" | "选择协助卡" | "协助卡选择" | "选择好友"
                        )
                    })
            }) && boxes.iter().any(|b| {
                b.confident_text(0.85).is_some_and(|t| {
                    t.contains("筛选")
                        || t.contains("升序")
                        || t.contains("降序")
                        || t.contains("关闭")
                })
            });
            if friend_picker {
                self.universal_close_streak = 0;
                return (SceneId::PrepDeck, Some(0xF600));
            }
            if uma_vision::probe_outing_modal(frame, mapper, &boxes).is_some() {
                self.universal_close_streak = 0;
                return (SceneId::Outing, Some(0xF660));
            }
            if let Some(vet) = veteran {
                self.universal_close_streak = 0;
                return (SceneId::VeteranRoster, Some(vet.subpage_tag()));
            }
            if matches!(
                uma_vision::observe_paddock(frame, mapper, &boxes, None),
                Some(uma_vision::ObservedPaddock::StyleModal { .. })
            ) {
                self.universal_close_streak = 0;
                return (SceneId::RaceEntry, Some(0xF650));
            }
            if let Some(hit) = modal {
                return self.modal_scene(hit);
            }
            if self.scene_recognizer.has_references()
                && let Some((scene, tag)) =
                    uma_vision::structural_screen::classify_career_screen_ocr(frame, mapper, &boxes)
            {
                self.universal_close_streak = 0;
                return (scene, Some(tag));
            }
            if matches!(self.recovery.previous_scene().or(self.last_known_scene),
                Some(SceneId::RaceEntry | SceneId::RaceResult | SceneId::CareerPlayback))
                && chrome.modal_header.is_none() && chrome.cutscene_skip.is_none()
                && !uma_vision::structural_screen::has_protected_modal_text(&boxes)
                && uma_vision::probe_in_race_skip_button(frame, mapper, &boxes).is_some()
            {
                self.universal_close_streak = 0;
                return (SceneId::CareerPlayback, Some(0xF502));
            }
            if let Some(page) = self.official_running(frame, mapper, &boxes) {
                self.universal_close_streak = 0;
                return (SceneId::SystemModal, Some(OFFICIAL_SUBPAGE + page.tag()));
            }
        }
        self.universal_close_streak = 0;
        (SceneId::Unknown, None)
    }

    fn modal_scene(&mut self, hit: uma_vision::UniversalScreenHit) -> (SceneId, Option<u16>) {
        use uma_vision::UniversalScreenHit as U;
        self.universal_close_streak = if matches!(hit, U::SafeClose { .. }) {
            self.universal_close_streak.saturating_add(1)
        } else {
            0
        };
        let (scene, subpage) = match hit {
            U::SafeAdvance { tag, .. } | U::ReturnHome { tag, .. } => {
                (SceneId::RaceResult, 0xF000 + tag)
            }
            U::ConnectionError { tag, .. } => (SceneId::ConnectionError, 0xF800 + tag),
            U::Maintenance {
                tag: uma_vision::universal_modal::AUTH_HOLD_TAG,
            } => (SceneId::SystemModal, AUTH_HOLD_SUBPAGE),
            U::Maintenance { tag } => (SceneId::SystemModal, 0xF800 + tag),
            U::FactorConfirmAccept { tag, .. } | U::FactorConfirmReroll { tag, .. } => (SceneId::FactorConfirm, 0xF200 + tag),
            U::StaminaModal { tag } => (SceneId::StaminaRecovery, 0xF400 + tag),
            U::SafeDismiss { tag, .. } => (SceneId::SystemModal, 0xF300 + tag),
            U::SafeClose { tag, .. } if self.universal_close_streak >= 2 => {
                (SceneId::SystemModal, 0xF100 + tag)
            }
            U::SafeClose { .. } => return (SceneId::Unknown, None),
            U::Loading => {
                self.universal_loading = true;
                return (SceneId::Unknown, None);
            }
        };
        (scene, Some(subpage))
    }
}

#[cfg(test)]
#[path = "../../../tests/p1a/recognition.rs"]
mod p1a_recognition;

#[cfg(test)]
mod tests {
    use super::*;
    use uma_vision::ocr::OcrFrameResult;

    #[test]
    fn rank_and_both_concert_controls_identify_a_reward_page_without_a_template() {
        use uma_core::{PixelFormat, StageRect};
        let mut bytes = [42, 42, 42, 255].repeat(450 * 800);
        for y in 757..785 {
            for (x, color) in [(47, [255, 80, 137, 255]), (235, [108, 210, 35, 255])] {
                for col in x..x + 165 {
                    let start = (y * 450 + col) * 4;
                    bytes[start..start + 4].copy_from_slice(&color);
                }
            }
        }
        let frame = Frame {
            frame_id: 1, captured_at_ms: 0, width: 450, height: 800,
            format: PixelFormat::Rgba8, bytes: bytes.into(),
        };
        let mapper = ViewportMapper::from_size(450, 800).unwrap();
        let label = |text: &str, x, y| uma_vision::OcrTextBox {
            text: text.into(), confidence: 0.99, rect_px: StageRect { x, y, width: 22, height: 17 },
        };
        let boxes = vec![
            label("前往演出", 113, 758), label("获得道具", 26, 391),
            label("第", 60, 184), label("1", 110, 177), label("名", 151, 184),
        ];
        let read = |labels: Vec<_>| {
            let mut rt = RuntimeController::from_config(&AppConfig::default());
            rt.cached_ocr_frame = Some((frame.clone(), Arc::new(labels)));
            rt.recognize_settled_scene(&frame, &mapper).0
        };
        assert_eq!(read(boxes.clone()), SceneId::RaceResult);
        for absent in [0, 1, 3] {
            let mut partial = boxes.clone();
            partial.remove(absent);
            assert_ne!(read(partial), SceneId::RaceResult);
        }
    }

    #[test]
    fn disabled_only_evolution_page_retains_scene_and_scrolls_without_a_tap() {
        use crate::{ObservedControls, ScenarioContext, ScenarioRouter, Watchdog, runtime_tests};
        use uma_core::{ActionIntent, PixelFormat, StageRect, StateSource};
        let mut rgba = [208, 208, 208, 255].repeat(180 * 320);
        for y in 64..94 {
            for x in 172..178 {
                let i = 4 * (y * 180 + x);
                rgba[i..i + 4].copy_from_slice(&[123, 121, 140, 255]);
            }
        }
        let frame = Frame {
            frame_id: 1, captured_at_ms: 0, width: 180, height: 320,
            format: PixelFormat::Rgba8, bytes: rgba.into(),
        };
        let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
        let label = |text: &str, x, y| uma_vision::OcrTextBox {
            text: text.into(), confidence: 1.0,
            rect_px: StageRect { x, y, width: 36, height: 12 },
        };
        let boxes = [label("技能进化", 72, 10), label("分支甲", 40, 92), label("锁定", 92, 92)];
        assert!(evolution_scene(&frame, &mapper, &boxes[1..]).is_none());
        let (scene, _) = evolution_scene(&frame, &mapper, &boxes).unwrap();
        assert_eq!(scene, SceneId::SkillEvolution);
        let evo = uma_vision::observe_skill_evolution(&frame, &mapper, &boxes).unwrap();
        assert_eq!(evo.disabled_labels, ["分支甲"]);
        assert!(evo.options.is_empty() && evo.confirm_tap.is_none() && evo.skip_tap.is_none());
        let controls = ObservedControls { skill_evolution: Some(evo), ..Default::default() };
        let game = crate::StateCommitter::new("test", StateSource::Vision)
            .commit(runtime_tests::proposal("evo")).unwrap();
        let cfg = AppConfig::default();
        let screen = runtime_tests::screen(scene);
        let mut ctx = ScenarioContext::new(&game, &screen, &cfg, 0);
        crate::vision_skill_shop::bind_skill_evolution(&mut ctx, &controls, None);
        let mut router = ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0));
        assert!(matches!(router.decide(&ctx).intent, ActionIntent::Swipe { .. }));
    }

    #[test]
    fn incomplete_reads_and_reused_frame_metadata_never_replay_text() {
        let mut cache = None;
        let mut frame = Frame {
            frame_id: 4, captured_at_ms: 1, width: 8, height: 8,
            format: uma_core::PixelFormat::Rgba8, bytes: vec![0; 256].into(),
        };
        let read = |complete: bool| Some(OcrFrameResult {
            complete,
            failed_regions: usize::from(!complete),
            boxes: vec![uma_vision::OcrTextBox {
                text: "quote".into(), confidence: 1.0,
                rect_px: uma_core::StageRect { x: 2, y: 2, width: 2, height: 2 },
            }],
        });
        assert!(read_ocr(&mut cache, &frame, || read(false)).is_empty());
        assert!(cache.is_none());
        assert!(read_ocr(&mut cache, &frame, || None).is_empty());
        assert!(cache.is_none());
        let first = read_ocr(&mut cache, &frame, || read(true));
        let repeated = read_ocr(&mut cache, &frame, || panic!("re-read identical frame"));
        assert!(Arc::ptr_eq(&first, &repeated));
        Arc::make_mut(&mut frame.bytes)[144] = 1;
        assert!(read_ocr(&mut cache, &frame, || None).is_empty());
        assert!(cache.is_none());
    }


}
