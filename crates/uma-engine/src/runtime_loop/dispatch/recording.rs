//! Record what the engine knew when choosing the action separately from
//! what the device accepted and from any receipt on a subsequent frame.
use super::{DispatchFrame, RuntimeFrameBridge};
use serde_json::{Value, json};

impl DispatchFrame<'_> {
    /// Describe the physical row that was sent. Never export the OCR or the advisor's free text.
    pub(super) fn record_event_choice(
        &self, row: &mut Value, event: &uma_brain::EventDecision, intent: &uma_core::ActionIntent,
    ) {
        let uma_core::ActionIntent::Tap { x, y, .. } = intent else { return };
        let Some((index, _)) = self.flow_input.choice_buttons.iter().find(|(_, p)| *p == (*x, *y)) else { return };
        let configured = event.matched_event_id.and_then(|id| self.cfg.events.overrides.get(&id));
        row["event_choice"] = json!({
            "event_id": event.matched_event_id, "configured_index": configured,
            "source": if event.known { event.source } else { "fallback_first" },
            "selected_index": index, "title_read": self.controls.event_title_ocr.is_some(),
        });
    }
}

impl RuntimeFrameBridge {
    pub(super) fn record_uaf_frame(
        &self,
        recorder: &crate::diagnostics::UafRecording,
        f: &DispatchFrame<'_>,
        dispatch: Option<&str>,
    ) {
        let receipt = f
            .receipt
            .map(|tx| json!({"kind": tx.kind, "action_key": tx.action_key}));
        let hud = f.controls.hud_turn.as_ref();
        let event = {
            let rt = self.runtime.lock().expect("runtime poisoned");
            let views = self.runtime_views.read().expect("views poisoned");
            let route = views
                .latest_flow_intent
                .as_ref()
                .and_then(|intent| rt.router.uaf.action_source(f.screen.frame_id, intent));
            let tracker = &rt.vision_tracker;
            let deck = tracker
                .deck_slots
                .each_ref()
                .map(|slot| slot.as_ref().map(|s| (s.card_id, s.limit_break)));
            json!({
                "time_ms": f.now_ms, "frame_id": f.raw_frame.frame_id,
                "scene": f.screen.scene, "stable": f.screen.stable, "subpage": f.scene_subpage,
                "turn": f.game.and_then(|g| g.valid_turn()), "revision": f.game.map(|g| g.input_rev),
                "commit": f.game.map(|g| g.identity.commit_seq.0),
                "hud_turn": hud.and_then(|h| h.turn), "mood": hud.and_then(|h| h.mood),
                "stats": hud.map(|h| h.five_status), "skill_pt": hud.and_then(|h| h.skill_pt),
                "shop_skill_pt": f.controls.skill_shop.as_ref().and_then(|s| s.skill_pt),
                "vital_pct": hud.and_then(|h| h.vital_pct), "capacity": f.controls.max_vital_reading(),
                "selected": f.controls.selected_training, "uaf": f.controls.uaf,
                "second_look": tracker.uaf.reading.reread,
                "trainee_id": tracker.uma_id, "deck": deck, "board": tracker.uaf.observed_state,
                "race_list": f.controls.race_list, "goal_race": f.controls.goal_race,
                "race_entry": f.game.and_then(|g| rt.vision_race.active_entered_race(g)),
                "race_skipped": f.game.map(|g| rt.vision_race.is_turn_skipped(&g.identity.run_id, g.turn)),
                "last_settled_race": tracker.uaf.history.races.last_key_value().map(|(_, r)| r),
                "rank": f.controls.race.finish_rank, "advice": tracker.uaf.reading.advice(),
                "parity": views.vision_parity, "intent": views.latest_flow_intent,
                "dispatch": dispatch, "receipt": receipt, "action_source": route,
            })
        };
        recorder.push(f.raw_frame, event);
    }
}
