//! One JSON line per picture with what the skill pages read. No device, paths or raw OCR.
use serde_json::{Value, json};
use uma_core::{Frame, SceneId};
use uma_engine::ObservedControls;

pub(super) fn observation(frame: &Frame, scene: SceneId, c: &ObservedControls) -> Value {
    json!({
        "index": frame.frame_id, "size": [frame.width, frame.height], "scene": scene,
        "shop": c.skill_shop, "cart_empty": c.skill_cart_empty, "open": c.skill_open,
        "hud_skill_pt": c.hud_turn.as_ref().and_then(|h| h.skill_pt),
        "modal": c.skill_modal.as_ref().map(|m| format!("{m:?}")),
        "evolution": c.skill_evolution.as_ref().map(|e| format!("{e:?}")),
        "evolved": c.evolved_skill_ids, "completion": c.career_completion,
        "acquired_close": c.skill_acquired_close, "continue": c.continue_button, "dismiss": c.dismiss_notice,
    })
}
