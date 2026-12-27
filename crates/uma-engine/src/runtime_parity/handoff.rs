//! Input authority and ordering for a single capture stream.
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Default)]
pub(crate) struct Handoff {
    generation: Arc<AtomicU64>,
    last_frame: Option<u64>,
}

impl Handoff {
    pub(crate) fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub(crate) fn start_stream(&mut self) -> Arc<AtomicU64> {
        // A replacement device can restart frame numbering at one.
        self.last_frame = None;
        Arc::clone(&self.generation)
    }

    pub(super) fn advance(&mut self) {
        self.generation.fetch_add(1, Ordering::Release);
    }

    // Both device backends allocate a monotonic frame ID. The wall clock may move
    // either way while copying pixels and is never evidence of input ownership.
    pub(crate) fn begin(&mut self, generation: u64, frame_id: u64) -> bool {
        if generation != self.generation() || self.last_frame.is_some_and(|id| frame_id <= id) {
            return false;
        }
        self.last_frame = Some(frame_id);
        true
    }

    pub(crate) fn current(&self, generation: u64, frame_id: Option<u64>) -> bool {
        self.generation() == generation && frame_id.is_none_or(|id| self.last_frame == Some(id))
    }
}
