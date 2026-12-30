use serde::{Deserialize, Deserializer, Serialize};

/// Each colour has its own rates in memory, even for a file written before 0.1.9.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "StoredRates", into = "StoredRates")]
pub struct StarPercent {
    pub blue: [u16; 3],
    pub red: [u16; 3],
    pub green: [u16; 3],
    pub white: [u16; 3],
}

impl StarPercent {
    pub const MAX: u16 = 1000;
}

impl Default for StarPercent {
    fn default() -> Self {
        Self { blue: [20, 30, 100], red: [20, 30, 100], green: [50, 80, 100], white: [50, 80, 100] }
    }
}

/// Omit equal green rates so a scheme that still fits the old format can be shared with 0.1.8.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredRates {
    blue: [u16; 3],
    red: [u16; 3],
    #[serde(default, deserialize_with = "green_rates", skip_serializing_if = "Option::is_none")]
    green: Option<[u16; 3]>,
    white: [u16; 3],
}

// Only an absent key inherits the white rates. Reject null, just like a malformed array.
fn green_rates<'de, D: Deserializer<'de>>(d: D) -> Result<Option<[u16; 3]>, D::Error> {
    <[u16; 3]>::deserialize(d).map(Some)
}

impl From<StoredRates> for StarPercent {
    fn from(r: StoredRates) -> Self {
        Self { blue: r.blue, red: r.red, green: r.green.unwrap_or(r.white), white: r.white }
    }
}

impl From<StarPercent> for StoredRates {
    fn from(r: StarPercent) -> Self {
        let green = (r.green != r.white).then_some(r.green);
        Self { blue: r.blue, red: r.red, green, white: r.white }
    }
}
