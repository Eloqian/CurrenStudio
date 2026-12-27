//! Live picture pacing. While idle, extra captures between observations keep motion smooth
//! without running any recognition; a still picture falls back to the observation rate.

use std::sync::Arc;
use std::time::{Duration, Instant};

use uma_core::Frame;

use super::sampled_frame_hash;
use crate::frame_stream::{FrameBroadcaster, PREVIEW_JPEG_QUALITY};

const MOVING_FPS: u32 = 15;
const MIN_INTERVAL: Duration = Duration::from_millis(60);
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(2);
const STILL_AFTER: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct PreviewPacer {
    published: Option<Instant>,
    hash: Option<u64>,
    moved: Option<Instant>,
}

impl PreviewPacer {
    /// The next picture is published even if its samples match the last one.
    pub(super) fn forget_picture(&mut self) {
        self.hash = None;
    }

    pub(super) fn offer(
        &mut self, broadcaster: &FrameBroadcaster, tag: &str, viewport_ver: u64, frame: &Arc<Frame>, now: Instant,
    ) {
        if !broadcaster.has_subscribers() {
            *self = Self::default();
            return;
        }
        let since = self.published.map(|at| now.duration_since(at));
        if since.is_some_and(|age| age < MIN_INTERVAL) {
            return;
        }
        let hash = sampled_frame_hash(frame);
        let changed = self.hash.replace(hash) != Some(hash);
        if changed {
            self.moved = Some(now);
        }
        if changed || since.is_none_or(|age| age >= KEEPALIVE_INTERVAL) {
            let _ = broadcaster.publish_preview_if_subscribed(
                tag, viewport_ver, Arc::clone(frame), PREVIEW_JPEG_QUALITY,
            );
            self.published = Some(now);
        }
    }

    /// How soon the picture needs another capture, or None when it is still.
    pub(super) fn interval(&self, configured_fps: u32, now: Instant) -> Option<Duration> {
        let moving = self.moved.is_some_and(|at| now.duration_since(at) < STILL_AFTER);
        moving.then(|| Duration::from_secs(1) / configured_fps.clamp(1, MOVING_FPS))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_core::PixelFormat;

    fn frame(shade: u8) -> Arc<Frame> {
        Arc::new(Frame {
            frame_id: u64::from(shade), width: 72, height: 128, captured_at_ms: 1,
            format: PixelFormat::Rgba8, bytes: vec![shade; 72 * 128 * 4].into(),
        })
    }

    #[test]
    fn motion_raises_the_rate_and_a_still_picture_lowers_it_again() {
        let broadcaster = FrameBroadcaster::new();
        let mut pacer = PreviewPacer::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        pacer.offer(&broadcaster, "a", 1, &frame(1), at(0));
        assert_eq!(pacer.interval(20, at(0)), None);
        assert_eq!(broadcaster.metrics().encoded_frames, 0);

        let _rx = broadcaster.subscribe();
        for (ms, shade, published) in
            [(0, 1, 1), (30, 2, 1), (66, 2, 2), (132, 3, 3), (900, 3, 3), (2132, 3, 4), (2200, 4, 5)]
        {
            pacer.offer(&broadcaster, "a", 1, &frame(shade), at(ms));
            assert_eq!(broadcaster.metrics().encoded_frames, published, "{ms} ms");
        }
        assert_eq!(pacer.interval(20, at(2300)), Some(Duration::from_secs(1) / 15));
        assert_eq!(pacer.interval(5, at(2300)), Some(Duration::from_millis(200)));
        assert_eq!(pacer.interval(20, at(3200)), None);
    }
}
