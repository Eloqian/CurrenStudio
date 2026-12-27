//! Daily and standalone operations driven by caller-supplied observations.
pub mod notice_feed;
pub mod notice_text;
pub mod notifier;
pub mod ops_extras;
pub mod ops_scheduler;
pub mod profile_store;
pub mod race_schedule_store;
pub mod standalone_deltas;
pub mod standalone_flows;
pub mod update_check;

pub use notice_feed::*;
pub use notice_text::*;
pub use notifier::*;
pub use ops_extras::*;
pub use ops_scheduler::*;
pub use profile_store::*;
pub use race_schedule_store::*;
pub use standalone_deltas::*;
pub use standalone_flows::*;
pub use update_check::*;

use crate::flow::Point;
use uma_core::ActionIntent;

#[derive(Clone, Copy, Debug)]
pub struct ScrollGesture {
    pub from: Point,
    pub to: Point,
    pub duration_ms: u32,
}

impl ScrollGesture {
    pub(crate) fn intent(self, reason: &str) -> ActionIntent {
        ActionIntent::Swipe {
            x1: self.from.0,
            y1: self.from.1,
            x2: self.to.0,
            y2: self.to.1,
            duration_ms: self.duration_ms,
            reason: reason.into(),
        }
    }
}
