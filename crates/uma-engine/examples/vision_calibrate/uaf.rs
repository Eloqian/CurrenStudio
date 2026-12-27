//! Offline JSONL replay for UAF calibration. No device, names, paths, raw OCR or portrait vectors.
use serde_json::{Value, json};
use uma_core::{Frame, SceneId};
use uma_engine::ObservedControls;

pub(super) fn observation(frame: &Frame, scene: SceneId, controls: &ObservedControls) -> Value {
    let hud = controls.hud_turn.as_ref();
    let detail = controls.selected_tile_detail.as_ref().map(|d| {
        let partners: Vec<_> = d
            .partners
            .iter()
            .map(|p| {
                json!({
                    "deck_slot": p.deck_slot, "npc_slot": p.npc_slot, "type": p.card_type,
                    "bond": p.bond_pct, "hint": p.has_hint, "ring": p.ring,
                })
            })
            .collect();
        json!({
            "slot": d.slot, "stats": d.stat_gains, "sp": d.skill_pt_gain,
            "fail": d.fail_rate, "vital_delta_pct": d.vital_delta_pct, "partners": partners,
        })
    });
    json!({
        "index": frame.frame_id, "size": [frame.width, frame.height], "scene": scene,
        "turn": hud.and_then(|v| v.turn), "mood": hud.and_then(|v| v.mood),
        "stats": hud.map(|v| v.five_status), "skill_pt": hud.and_then(|v| v.skill_pt),
        "vital_pct": hud.and_then(|v| v.vital_pct),
        "max_vital": hud.and_then(|v| v.observed_max_vital),
        "trainee_id": controls.observed_uma_id,
        "deck": controls.deck_slots.as_ref().map(|slots|
            slots.each_ref().map(|s| (s.card_id, s.limit_break))),
        "selected": controls.selected_training, "detail": detail,
        "options": controls.turn_options.iter().map(|o| (o.train, o.target)).collect::<Vec<_>>(),
        "open_training": controls.training_entry, "dismiss": controls.dismiss_notice,
        "continue": controls.continue_button, "uaf": controls.uaf,
    })
}
