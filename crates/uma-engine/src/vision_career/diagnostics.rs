//! Export-only evidence. It survives tracker replacement but never goes into a
//! checkpoint or participates in a decision. Only changes enter the timeline.
mod readings;

use super::VisionCareerTracker;
use crate::runtime_loop::unix_now_ms;
use crate::{CommittedSnapshot, ObservedControls};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::VecDeque;
use uma_core::{ActionIntent, Frame, SceneId};
use uma_vision::ScreenSnapshot;

const HISTORY: usize = 64;

#[derive(Debug, Default, Serialize)]
pub(super) struct Trace {
    pub(super) checkpoint_open: Option<Value>,
    last_write: Option<Value>,
    last_write_problem: Option<Value>,
    first_hud: Option<Value>,
    run_first_hud: Option<Value>,
    first_check: Option<Value>,
    last_check: Option<Value>,
    timeline: VecDeque<Value>,
    recent_inputs: VecDeque<Value>,
    recent_event_choices: VecDeque<Value>,
    last_pause: Option<Value>,
    last_restart: Option<Value>,
    #[serde(skip)]
    page: readings::Page,
    #[serde(skip)]
    previous: Option<u16>,
}

fn push(log: &mut VecDeque<Value>, event: Value) {
    if log.len() == HISTORY {
        log.pop_front();
    }
    log.push_back(event);
}

impl Trace {
    pub(super) fn new_run(&mut self) {
        self.run_first_hud = None;
        self.previous = None;
        self.page = Default::default();
    }

    pub(super) fn transition(&mut self, event: &str, from: u16, to: Option<u16>) {
        push(
            &mut self.timeline,
            json!({
                "ts_ms": unix_now_ms(), "event": event, "from": (from > 0).then_some(from), "turn": to,
            }),
        );
    }

    pub(super) fn check(&mut self, origin: &str, scene: SceneId, result: &str, mut evidence: Value) {
        let ts = unix_now_ms();
        push(
            &mut self.timeline,
            json!({
                "ts_ms": ts, "event": "checkpoint_check", "source": origin, "scene": scene,
                "saved_turn": evidence["saved_turn"], "turn": evidence["turn"], "result": result,
            }),
        );
        evidence["ts_ms"] = ts.into();
        evidence["scene"] = json!(scene);
        evidence["source"] = origin.into();
        evidence["result"] = result.into();
        self.first_check.get_or_insert_with(|| evidence.clone());
        self.last_check = Some(evidence);
    }

    pub(super) fn write_result(
        &mut self,
        turn: u16,
        result: &'static str,
        reason: Option<&'static str>,
        discarded: Option<u16>,
    ) {
        let changed = self
            .last_write
            .as_ref()
            .is_none_or(|w| w["result"] != result || w["reason_code"].as_str() != reason);
        // Keep the cause of a skipped write or discard once per turn.
        if !changed && discarded.is_none() && self.last_write.as_ref().is_some_and(|w| w["turn"] == turn) {
            return;
        }
        let event = json!({
            "ts_ms": unix_now_ms(), "event": "checkpoint_write", "turn": turn,
            "result": result, "reason_code": reason, "discarded_turn": discarded,
        });
        if result != "saved" {
            self.last_write_problem = Some(event.clone());
            push(&mut self.timeline, event.clone());
        } else if changed && self.last_write.is_some() {
            push(&mut self.timeline, event.clone());
        }
        self.last_write = Some(event);
    }

    fn hud(&mut self, turn: u16, scene: SceneId, tracking: bool, stats: [Option<u16>; 5]) {
        if self.previous == Some(turn) {
            return;
        }
        match self.previous.replace(turn) {
            None => {
                let first = json!({
                    "ts_ms": unix_now_ms(), "event": "first_hud", "turn": turn,
                    "scene": scene, "tracking_from_turn1": tracking, "stats": stats,
                });
                self.first_hud.get_or_insert_with(|| first.clone());
                self.run_first_hud = Some(first.clone());
                push(&mut self.timeline, first);
            }
            Some(prev) if turn > prev + 1 => self.transition("turn_gap", prev, Some(turn)),
            _ => {}
        }
    }
}

impl VisionCareerTracker {
    pub(crate) fn clear_diagnostics(&mut self) {
        *self.trace = Trace::default();
    }

    pub(crate) fn diagnostic_report(&self) -> Value {
        let mut report = json!(&self.trace);
        report["checkpoint"] = self
            .checkpoint
            .as_ref()
            .map_or_else(|| json!({"enabled": false}), |store| store.diagnostic_state());
        report["current"] = self.readings();
        report
    }

    pub(crate) fn trace_event(&mut self, event: &'static str) {
        push(
            &mut self.trace.timeline,
            json!({
                "ts_ms": unix_now_ms(), "event": event,
                "turn": self.bundle.as_ref().map(|b| b.turn), "scene": self.last_scene,
            }),
        );
    }

    pub(crate) fn trace_observation(&mut self, screen: &ScreenSnapshot, controls: &ObservedControls) {
        let turn = self.bundle.as_ref().map(|b| b.turn);
        // A carried turn from the committer or a cached training cannot start this clock.
        if let Some(hud) = &controls.hud_turn
            && let Some(day) = hud.turn.filter(|t| Some(*t) == turn)
        {
            self.trace
                .hud(day, screen.scene, self.started_from_turn1, hud.five_status);
        }
        self.trace.page.observe(screen, controls, turn);
    }

    /// The result describes contact with the device, not whether the game accepted it.
    pub(crate) fn trace_input(
        &mut self,
        now_ms: u64,
        game: Option<&CommittedSnapshot>,
        scene: SceneId,
        frame: &Frame,
        intent: &ActionIntent,
        result: &str,
    ) -> Option<&mut Value> {
        let (kind, reason, cost, x, y) = match intent {
            ActionIntent::Tap { reason, x, y } => ("tap", reason, None, x, y),
            ActionIntent::Swipe { reason, x1, y1, .. } => ("swipe", reason, None, x1, y1),
            ActionIntent::LongPress { reason, x, y, .. } => ("long_press", reason, None, x, y),
            ActionIntent::ConsumableTap { reason, consumable, x, y, .. } => ("consumable_tap", reason, Some(consumable), x, y),
            _ => return None,
        };
        push(
            &mut self.trace.recent_inputs,
            json!({
                "ts_ms": now_ms, "scene": scene, "turn": game.and_then(CommittedSnapshot::valid_turn),
                "run_id": game.map(|g| &g.identity.run_id),
                "commit_seq": game.map(|g| g.identity.commit_seq.0),
                "frame_id": frame.frame_id, "width": frame.width, "height": frame.height, "x": x, "y": y,
                "kind": kind, "reason": reason, "consumable": cost, "result": result,
            }),
        );
        self.trace.recent_inputs.back_mut()
    }

    /// A training sweep can evict an event from the input log in a few turns.
    /// Keep the same sanitized record without any OCR text or configuration.
    pub(crate) fn keep_event_choice(&mut self) {
        if let Some(row) = self.trace.recent_inputs.back().filter(|r| r["event_choice"].is_object()) {
            push(&mut self.trace.recent_event_choices, row.clone());
        }
    }

    pub(crate) fn trace_restart_result(&mut self, succeeded: bool) {
        if let Some(last) = &mut self.trace.last_restart {
            last["device_ok"] = succeeded.into();
        }
    }

    /// Preserve the state before a handoff clears the reading or the next page replaces it.
    pub(crate) fn trace_interruption(
        &mut self,
        now_ms: u64,
        scene: SceneId,
        event: &'static str,
        code: &'static str,
    ) {
        let mut record = json!({
            "ts_ms": now_ms, "event": event, "scene": scene, "reason_code": code,
            "turn": self.bundle.as_ref().map(|b| b.turn),
        });
        push(&mut self.trace.timeline, record.clone());
        record["reading"] = self.readings();
        if event == "auto_pause" {
            self.trace.last_pause = Some(record);
        } else {
            record["device_ok"] = Value::Null;
            self.trace.last_restart = Some(record);
        }
    }
}
