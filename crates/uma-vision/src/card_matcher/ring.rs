//! The coloured ring around a portrait in friendship training.
use crate::color_probe::{HsvRange, hsv, samples};
use crate::AnchoredRegion;
use serde::{Deserialize, Serialize};
use uma_core::{Frame, ViewportMapper};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RingMark {
    pub region: AnchoredRegion,
    pub color: HsvRange,
}

/// Two places on the ring. It is the same picture for every card and lets the scene through.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct FriendshipRing {
    /// The yellow-green right edge. No training scene has this colour there.
    pub right: RingMark,
    /// The violet left edge.
    pub left: RingMark,
}

impl RingMark {
    fn share(&self, frame: &Frame, mapper: &ViewportMapper) -> Option<f32> {
        let crop = self.region.crop(frame, mapper)?;
        let (hits, total) = samples(&crop).fold((0u32, 0u32), |(hits, total), rgb| {
            (hits + u32::from(self.color.contains(hsv(rgb))), total + 1)
        });
        (total > 0).then(|| hits as f32 / total as f32)
    }
}

impl FriendshipRing {
    /// The ring fades in with only its inner line at first. Then it is neither there nor absent.
    pub fn observe(&self, frame: &Frame, mapper: &ViewportMapper) -> Option<bool> {
        let right = self.right.share(frame, mapper)?;
        if right <= 0.05 {
            return Some(false);
        }
        (right >= 0.60 && self.left.share(frame, mapper)? >= 0.30).then_some(true)
    }
}
