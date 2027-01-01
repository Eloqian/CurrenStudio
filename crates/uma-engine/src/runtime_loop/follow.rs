use super::*;
use crate::ObservedControls;
use crate::follow::{FollowPicture, FollowReading, FollowStatus};

impl RuntimeFrameBridge {
    /// Called under frame_step, before the frame is offered to any automation or receipt owner.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn observe_follow(
        &self,
        frame: &Frame,
        mapper: &ViewportMapper,
        stable: bool,
        hint: Option<(SceneId, Option<u16>)>,
        generation: u64,
        cfg: &AppConfig,
        chrome: Option<uma_vision::chrome::ChromeFacts>,
    ) {
        let stable = stable && self.preview_landed(frame, mapper);
        let (instance, epoch, prev) = {
            let c = self.committer.read().expect("committer poisoned");
            (
                c.instance_id().to_owned(),
                c.current_epoch(),
                c.latest().cloned(),
            )
        };
        if !stable && self.keeps_page(frame, mapper, hint) {
            self.drop_done_tap(frame, mapper);
            return;
        }
        let (scene, tag, controls, seen_before) = if stable {
            self.follow_controls(frame, mapper, hint, generation, chrome)
        } else {
            (SceneId::Unknown, None, Arc::default(), false)
        };
        if stable && scene == SceneId::Unknown && self.keeps_page(frame, mapper, hint) {
            self.drop_done_tap(frame, mapper);
            return;
        }
        let mut counts = stable && scene != SceneId::Unknown;
        if counts {
            let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
            rt.vision_tracker.uaf.event_text.by_hand = true;
            rt.follow.as_mut().expect("active follow session").seen_ms = Some(frame.captured_at_ms);
            // A lower turn needs a second picture. The same one read again is none.
            counts = !(seen_before && rt.vision_tracker.is_pending_rewind());
        }
        let screen = ScreenSnapshot {
            scene,
            frame_id: frame.frame_id,
            confidence: if stable && scene != SceneId::Unknown {
                1.
            } else {
                0.
            },
            stable,
        };
        let committed = counts
            && rules::observe_and_propose_vision(
                &self.committer,
                &self.runtime,
                prev.as_ref(),
                epoch,
                ScenarioKind::Uaf,
                &screen,
                &controls,
            );
        let game = self
            .committer
            .read()
            .expect("committer poisoned")
            .latest()
            .cloned();
        let solver = self.solve.uaf_solver();
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        if let Err(error) =
            rt.observe_account(controls.parity.account_id.as_deref(), unix_now_ms(), false, None)
        {
            rt.hold_account_error(error);
        }
        let valid = game.as_ref().filter(|g| {
            g.fresh
                && g.identity.instance_id == instance
                && g.identity.source_epoch == epoch
                && !rt.vision_tracker.is_pending_rewind()
        });
        let reading = if let Some(game) = valid.filter(|_| stable && scene != SceneId::Unknown) {
            let pending = self.executor.lock().expect("executor poisoned").as_ref().is_some_and(|ex| ex.ledger().active().is_some());
            crate::vision_aptitudes::sync_aptitudes(&mut rt, game, scene, &controls, pending);
            let mut follow = rt.follow.take().expect("active follow session");
            let reading = follow.observe(
                &mut rt,
                game,
                scene,
                &controls,
                cfg,
                solver.as_ref(),
            );
            rt.follow = Some(follow);
            let kept = scene == SceneId::SystemModal && tag == Some(0xF315);
            let stats = rt.ocr.as_ref().filter(|_| kept)
                .and_then(|ocr| uma_vision::structural_screen::finished_stats(frame, mapper, ocr));
            rt.follow_result(&game.identity, scene, &controls, cfg, kept, stats);
            // What has been read so far survives a restart of the program.
            rt.checkpoint_after_frame(Some(game), scene, tag, &controls);
            reading
        } else {
            FollowReading {
                status: FollowStatus::default(),
                advice: None,
                missing_fields: Vec::new(),
                missing_cards: Vec::new(),
            }
        };
        let has_observation = rt.vision_tracker.bundle.is_some()
            || !reading.missing_fields.is_empty()
            || !reading.missing_cards.is_empty();
        let parity = has_observation.then(|| {
            let tier = if reading.status.encounter_choices.is_some() || reading.status.advice.as_ref()
                .is_some_and(|a| a.reasons.iter().any(|r| matches!(r.code.as_str(), "history_comparison" | "encounter_agrees"))) {
                crate::vision_uaf_reading::comparison::TIER
            } else if reading.advice.is_some() {
                "uaf_nn"
            } else {
                "uaf_observing"
            };
            let mut status =
                rt.vision_tracker
                    .observation_status(tier, None, reading.missing_fields);
            status.missing_cards = reading.missing_cards;
            status
        });
        drop(rt);
        let scene_changed = {
            let mut capture = self.capture_state.write().expect("capture state poisoned");
            let changed = capture.last_scene != scene;
            capture.last_scene = scene;
            changed
        };
        let mut views = self.runtime_views.write().expect("runtime views poisoned");
        let changed = views.follow.as_ref() != Some(&reading.status)
            || views.follow_advice != reading.advice
            || views.vision_parity != parity;
        views.follow = Some(reading.status);
        views.follow_advice = reading.advice;
        views.vision_parity = parity;
        drop(views);
        if committed || scene_changed || changed {
            self.notify();
        }
    }

    /// The numbers of a training slide in one after the other, and the page counts as settled
    /// before the last of them. A training is only read once two pictures of it agree.
    fn preview_landed(&self, frame: &Frame, mapper: &ViewportMapper) -> bool {
        let last = self.capture_state.read().expect("capture state poisoned").last_scene;
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        let layout = rt.uaf_layout.clone();
        let Some(follow) = rt.follow.as_mut() else { return true };
        let previous = follow.previous.replace(frame.clone());
        let Some((layout, slot)) = layout.and_then(|layout| {
            let slot = uma_vision::uaf_selected_training(frame, mapper, &layout)?;
            Some((layout, slot))
        }) else { return true };
        // A quick switch can be the last picture before starting. The banner and
        // outfit can still match another card during the animation, after the
        // failure bubble has gone. Settled pages have their own full reading.
        if last == SceneId::Training && uma_vision::uaf_preview_landed(frame, mapper, &layout, slot) {
            follow.note_selected(slot);
        }
        // A hint mark can keep a portrait moving, so a preview has landed by then in any case.
        let since = follow.selected_since.filter(|(shown, _)| *shown == slot).map_or(frame.captured_at_ms, |(_, ms)| ms);
        follow.selected_since = Some((slot, since));
        frame.captured_at_ms.saturating_sub(since) >= super::burst::UNSETTLED_MS
            || previous.is_some_and(|previous| uma_vision::uaf_preview_still(&previous, frame, mapper, &layout, slot))
    }

    /// The advice stays while the page moves. The training it names can be selected by then, and
    /// a second tap would start it. Only another one on screen speaks for the tap.
    fn drop_done_tap(&self, frame: &Frame, mapper: &ViewportMapper) {
        let layout = self.runtime.lock().expect("runtime mutex poisoned").uaf_layout.clone();
        let shown = layout.and_then(|layout| uma_vision::uaf_selected_training(frame, mapper, &layout));
        let mut views = self.runtime_views.write().expect("runtime views poisoned");
        let next = views.follow.as_mut().and_then(|follow| follow.next.as_mut())
            .filter(|next| next.code == "view_training" && (shown.is_none() || next.slot == shown));
        let Some(next) = next else { return };
        (next.code, next.slot) = ("hold".into(), shown);
        drop(views);
        self.notify();
    }

    /// The trainee moves or the player turns to the next training: the page of the last reading
    /// is still there, or was a moment ago. What was said about it stays until another page
    /// is read or none has been seen for as long as a training takes to slide in.
    fn keeps_page(&self, frame: &Frame, mapper: &ViewportMapper, hint: Option<(SceneId, Option<u16>)>) -> bool {
        const SLIDE_MS: u64 = 600;
        let Some((hint, _)) = hint else { return false };
        let last = self.capture_state.read().expect("capture state poisoned").last_scene;
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        let same = rt.page_shown(frame, mapper, hint) == last;
        let follow = rt.follow.as_mut().expect("active follow session");
        if same {
            follow.seen_ms = Some(frame.captured_at_ms);
        }
        last != SceneId::Unknown
            && follow.seen_ms.is_some_and(|seen| frame.captured_at_ms.saturating_sub(seen) < SLIDE_MS)
    }

    fn follow_controls(
        &self,
        frame: &Frame,
        mapper: &ViewportMapper,
        hint: Option<(SceneId, Option<u16>)>,
        generation: u64,
        chrome: Option<uma_vision::chrome::ChromeFacts>,
    ) -> (SceneId, Option<u16>, Arc<ObservedControls>, bool) {
        let (scene, tag) = {
            let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
            if let Some(picture) = rt.follow.as_ref().and_then(|f| f.picture.as_ref())
                && picture.matches(frame, mapper, hint, generation)
            {
                return (picture.scene, picture.tag, Arc::clone(&picture.controls), true);
            }
            let chrome = chrome.unwrap_or_else(|| uma_vision::chrome::probe_chrome(frame, mapper));
            let observed = hint.unwrap_or_else(|| rt.scene_hint(frame, mapper, &chrome));
            rt.recognize_settled_scene_with_hint(frame, mapper, observed, &chrome)
        };
        let observer = self
            .frame_observer
            .read()
            .expect("frame observer poisoned")
            .clone();
        let controls: Arc<ObservedControls> =
            Arc::new(observer.map_or_else(Default::default, |observe| {
                observe(frame, mapper, true, scene)
            }));
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        rt.follow.as_mut().expect("active follow session").picture = Some(FollowPicture {
            frame: frame.clone(),
            mapper: mapper.clone(),
            hint,
            generation,
            scene,
            tag,
            controls: Arc::clone(&controls),
        });
        (scene, tag, controls, false)
    }
}
