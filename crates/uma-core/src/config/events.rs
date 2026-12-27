use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventChoiceConfig {
    pub prefer_energy: bool,
    pub overrides: BTreeMap<u32, i64>,
    pub pause_on_unknown: bool,
    pub vitality_rules: bool,
}

impl Default for EventChoiceConfig {
    fn default() -> Self {
        Self {
            prefer_energy: true,
            overrides: BTreeMap::new(),
            pause_on_unknown: false,
            vitality_rules: false,
        }
    }
}
