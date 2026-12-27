//! Settings that no longer exist. The files and profiles of players still carry them, and every
//! settings struct refuses keys it does not know.
use serde_json::Value;

/// Where the setting stood, and its name. Only this list grows when a setting goes.
const RETIRED: &[(&str, &[&str])] = &[
    ("/prep", &[
        "require_ep_bonus_45", "tp_wait_full_100", "switch_normal_after_cap",
        "min_blue_stars", "min_white_factors", "legacy_self_slot", "legacy_friend_slot",
    ]),
    ("/parity", &["prep"]),
];

pub(super) fn drop_from(config: &mut Value) {
    for (place, names) in RETIRED {
        if let Some(section) = config.pointer_mut(place).and_then(Value::as_object_mut) {
            section.retain(|name, _| !names.contains(&name.as_str()));
        }
    }
}
