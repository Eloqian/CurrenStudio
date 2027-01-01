//! Visit all trainings in one run of taps. Each settled picture goes to a
//! second OCR engine while the next page is still sliding in.
use super::*;
use std::sync::mpsc::{Receiver, Sender, channel};
use uma_vision::OcrTextBox;

/// The right training is photographed by now even if it never settled. Its
/// reading must still name the training, so a wrong page is not recorded.
pub(super) const UNSETTLED_MS: u64 = 700;
const RETAP_MS: u64 = 900;
const GIVE_UP_MS: u64 = 2_500;
const TRIES: u8 = 2;

pub(crate) struct ReadAhead {
    jobs: Sender<Frame>,
    done: Receiver<(Frame, Vec<OcrTextBox>)>,
}

impl ReadAhead {
    pub(crate) fn spawn(mut ocr: uma_vision::OcrEngine) -> Option<Self> {
        let (jobs, queue) = channel::<Frame>();
        let (results, done) = channel();
        std::thread::Builder::new().name("uma-read-ahead".into()).spawn(move || {
            for frame in queue {
                let boxes = ocr.recognize_checked(&frame).ok().filter(|r| r.complete)
                    .map(|r| r.boxes).unwrap_or_default();
                if results.send((frame, boxes)).is_err() {
                    break;
                }
            }
        }).ok()?;
        Some(Self { jobs, done })
    }
}

/// One turn's board. A consultation deals a new one.
#[derive(Clone, PartialEq, Eq)]
struct Board {
    instance: String,
    epoch: uma_core::SourceEpoch,
    run_id: String,
    turn: u16,
    consulted: u8,
}

struct Sweep {
    board: Board,
    /// Still to photograph. The first one has been tapped.
    slots: Vec<usize>,
    tapped_ms: u64,
    retapped: bool,
    previous: Option<Frame>,
    unread: Vec<(u64, usize)>,
}

#[derive(Default)]
pub(crate) struct Burst {
    pub(crate) reader: Option<ReadAhead>,
    sweep: Option<Sweep>,
    tried: Option<(Board, u8)>,
}

impl Burst {
    /// `action` is the first preview tap of a sweep, still to be sent.
    pub(crate) fn begin(&mut self, action: &ActionIntent, tracker: &crate::vision_career::VisionCareerTracker, now_ms: u64) {
        let ActionIntent::Tap { reason, .. } = action else { return };
        let Some(first) = reason.strip_prefix("preview training slot ").and_then(|s| s.parse::<usize>().ok()) else { return };
        let Some(b) = tracker.bundle.as_ref().filter(|_| self.reader.is_some() && self.sweep.is_none()) else { return };
        let board = Board {
            instance: b.instance_id.clone(), epoch: b.source_epoch,
            run_id: b.run_id.clone(), turn: b.turn, consulted: tracker.uaf.history.consulted_steps_this_turn,
        };
        let tries = self.tried.as_ref().filter(|(at, _)| *at == board).map_or(0, |(_, n)| *n);
        let open = b.pending_previews();
        let slots: Vec<usize> = std::iter::once(first)
            .chain((0..5).filter(|&i| i != first && open & (1 << i) != 0)).collect();
        if tries >= TRIES {
            return;
        }
        self.tried = Some((board.clone(), tries + 1));
        self.sweep = Some(Sweep {
            board, slots, tapped_ms: now_ms, retapped: false, previous: None, unread: Vec::new(),
        });
    }

    /// A preview tap has gone out.
    pub(crate) fn note_sent(&mut self, now_ms: u64) {
        if let Some(sweep) = &mut self.sweep {
            sweep.tapped_ms = now_ms;
        }
    }

    pub(crate) fn cancel(&mut self) {
        self.sweep = None;
    }
}

enum Next { Tap(usize), Wait, Done }

impl Sweep {
    /// `fresh` means that no other work was done since the picture was taken.
    fn look(&mut self, frame: &Frame, mapper: &ViewportMapper, layout: &uma_vision::UafRoiLayout,
            reader: &ReadAhead, fresh: bool, now_ms: u64) -> Next {
        let waited = now_ms.saturating_sub(self.tapped_ms);
        let Some(&slot) = self.slots.first() else {
            return if self.unread.is_empty() || waited >= GIVE_UP_MS { Next::Done } else { Next::Wait };
        };
        let shown = uma_vision::uaf_selected_training(frame, mapper, layout);
        let still = self.previous.as_ref()
            .is_some_and(|p| uma_vision::uaf_preview_still(p, frame, mapper, layout, slot));
        self.previous = Some(frame.clone());
        if shown == Some(slot) && (still || waited >= UNSETTLED_MS) {
            if reader.jobs.send(frame.clone()).is_err() {
                return Next::Done;
            }
            tracing::debug!(slot, waited, still, "training photographed");
            self.unread.push((frame.frame_id, slot));
            self.slots.remove(0);
            self.previous = None;
            self.retapped = false;
            self.tapped_ms = now_ms;
            return self.slots.first().map_or(Next::Wait, |&next| Next::Tap(next));
        }
        // Without a visible selection this may be another page. The ordinary
        // steps take over once the pictures already taken are read.
        if waited >= GIVE_UP_MS || (shown.is_none() && waited >= UNSETTLED_MS) {
            self.slots.clear();
            self.tapped_ms = now_ms;
            return if self.unread.is_empty() { Next::Done } else { Next::Wait };
        }
        // A second tap on a selected card would start that training, and the
        // game may have selected it since an older picture.
        if fresh && waited >= RETAP_MS && !self.retapped && shown.is_some() {
            self.retapped = true;
            return Next::Tap(slot);
        }
        Next::Wait
    }
}

impl RuntimeFrameBridge {
    /// Returns true while the sweep owns the frame.
    pub(super) fn step_burst(&self, frame: &Frame, mapper: &ViewportMapper, now_ms: u64) -> bool {
        let started = std::time::Instant::now();
        let running = *self.run_status.read().expect("run status poisoned") == SessionRunStatus::Running;
        let (finished, layout) = {
            let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
            let rt = &mut *rt;
            let Some(sweep) = rt.burst.sweep.as_mut() else { return false };
            let current = rt.vision_tracker.bundle.as_ref().is_some_and(|b| {
                b.instance_id == sweep.board.instance && b.source_epoch == sweep.board.epoch
                    && b.run_id == sweep.board.run_id && b.turn == sweep.board.turn
                    && rt.vision_tracker.uaf.history.consulted_steps_this_turn == sweep.board.consulted
            });
            let (Some(reader), Some(layout), true, true) =
                (rt.burst.reader.as_ref(), rt.uaf_layout.clone(), running, current)
            else {
                rt.burst.cancel();
                return false;
            };
            let finished: Vec<_> = reader.done.try_iter()
                .filter_map(|(frame, boxes)| {
                    let at = sweep.unread.iter().position(|&(id, _)| id == frame.frame_id)?;
                    let (_, slot) = sweep.unread.swap_remove(at);
                    Some((slot, frame, boxes))
                }).collect();
            (finished, layout)
        };
        let fresh = finished.is_empty();
        for (slot, shot, boxes) in finished {
            self.record_shot(slot, &shot, mapper, boxes);
        }
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        let burst = &mut rt.burst;
        let (Some(sweep), Some(reader)) = (burst.sweep.as_mut(), burst.reader.as_ref()) else { return false };
        let next = sweep.look(frame, mapper, &layout, reader, fresh, now_ms);
        let slot = match next {
            Next::Wait => return true,
            Next::Done => {
                burst.cancel();
                rt.vision_sweeper.reset();
                rt.router.note_sweep_progress(now_ms);
                return false;
            }
            Next::Tap(slot) => slot,
        };
        rt.router.note_sweep_progress(now_ms);
        drop(rt);
        let Some((x, y)) = uma_vision::uaf_training_tap(mapper, &layout, slot) else { return false };
        self.tap_preview(frame, ActionIntent::Tap { x: x as i32, y: y as i32, reason: format!("preview training slot {slot}") }, now_ms);
        // The game's time to answer starts at the tap, not at the picture.
        self.runtime.lock().expect("runtime mutex poisoned").burst
            .note_sent(now_ms + started.elapsed().as_millis() as u64);
        true
    }

    fn record_shot(&self, slot: usize, shot: &Frame, mapper: &ViewportMapper, boxes: Vec<OcrTextBox>) {
        let Some(observe) = self.frame_observer.read().expect("frame observer poisoned").clone() else { return };
        self.runtime.lock().expect("runtime mutex poisoned").cached_ocr_frame = Some((shot.clone(), Arc::new(boxes)));
        let controls = observe(shot, mapper, true, SceneId::Training);
        let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
        let rt = &mut *rt;
        rt.vision_tracker.trace_burst_preview(shot.frame_id, &controls);
        let tracker = &mut rt.vision_tracker;
        // A read-ahead picture arrives before observe_frame can reconcile a swap.
        // Leave a different board to the live sweep.
        let history = &tracker.uaf.history;
        if let Some(page) = &controls.uaf.training
            && (crate::vision_assemble::differs(page.consultations_remaining, history.cards_left)
                || page.training_colors.iter().zip(history.training_colors).any(|(&a, b)| crate::vision_assemble::differs(a, b)))
        {
            return;
        }
        let refs = crate::PartnerReferences {
            cards: rt.card_db.as_ref(), portraits: rt.partner_index.as_deref(), deck_seen: tracker.uaf.deck_seen,
        };
        let Some(detail) = tracker.read_preview(slot, shot.frame_id, &controls, refs) else { return };
        let b = tracker.bundle.as_ref().expect("read on this board");
        let (instance, epoch, run) = (b.instance_id.clone(), b.source_epoch, b.run_id.clone());
        tracker.observe_frame(&instance, epoch, &run, uma_core::ScenarioKind::Uaf, SceneId::Training, &controls);
        let refs = crate::PartnerReferences { deck_seen: tracker.uaf.deck_seen, ..refs };
        tracker.record_swept_tile(slot, detail, controls.trainings[slot].as_ref(), refs);
    }

    /// The same authority checks as any other tap. A preview spends nothing.
    fn tap_preview(&self, frame: &Frame, intent: ActionIntent, now_ms: u64) {
        let screen = ScreenSnapshot { frame_id: frame.frame_id, scene: SceneId::Training, confidence: 1.0, stable: true };
        let authority = self.committer.read().expect("committer rwlock poisoned");
        let Some(game) = authority.latest().cloned().filter(|_| authority.input_lease() == InputLease::Auto) else { return };
        let mut executor = self.executor.lock().expect("executor mutex poisoned");
        let sent = executor.as_mut().map(|ex| {
            match ex.execute_for_account(&authority, &game.identity, &screen, &intent, None, Some(uma_core::ServerRegion::Cn)) {
                Ok(()) => "sent",
                Err(error) => {
                    tracing::warn!("preview tap failed: {error:?}");
                    "error"
                }
            }
        });
        drop(executor);
        drop(authority);
        if let Some(result) = sent {
            self.runtime.lock().expect("runtime mutex poisoned").vision_tracker
                .trace_input(now_ms, Some(&game), SceneId::Training, frame, &intent, result);
        }
        self.record_diag(now_ms, Some(&game), SceneId::Training, format!("{intent:?}"), StallLevel::Healthy, String::new());
    }
}

#[cfg(test)]
#[path = "burst_tests.rs"]
pub(super) mod tests;
