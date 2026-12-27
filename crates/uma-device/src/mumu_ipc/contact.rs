//! Contact lifetime and timed movement independent of the native SDK.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::{DeviceError, MuMuIpcSession, TapTiming, check_sdk, touch_exports};

impl MuMuIpcSession {
    pub(super) fn touch(
        &self,
        frame_id: Option<u64>,
        gesture: Gesture,
        cancelled: &AtomicBool,
    ) -> Result<TapTiming, DeviceError> {
        let (down, up) = touch_exports(self.api.touch_down, self.api.touch_up)?;
        self.with_input_display(frame_id, |display| {
            gesture.perform(
                display,
                cancelled,
                // SAFETY: Contact 1 is exclusive under the session lock. Moves reuse the contact.
                |x, y| unsafe { down(self.handle(), display, 1, x, y) },
                // SAFETY: Releases the same contact on the same display, including on cancellation.
                || unsafe { up(self.handle(), display, 1) },
            )
        })
    }

    pub fn tap_device_px_timed(
        &self,
        x: i32,
        y: i32,
        hold_ms: u64,
    ) -> Result<TapTiming, DeviceError> {
        self.touch(None, Gesture::hold(x, y, hold_ms), &AtomicBool::new(false))
    }
}

type Point = (i32, i32);

pub(super) struct Gesture {
    from: Point,
    to: Point,
    duration_ms: u64,
}

impl Gesture {
    pub(super) fn hold(x: i32, y: i32, duration_ms: u64) -> Self {
        Self {
            from: (x, y),
            to: (x, y),
            duration_ms,
        }
    }

    pub(super) fn swipe(from: Point, to: Point, duration_ms: u32) -> Self {
        Self {
            from,
            to,
            duration_ms: duration_ms.into(),
        }
    }

    pub(super) fn perform(
        self,
        display_id: i32,
        cancelled: &AtomicBool,
        mut down: impl FnMut(i32, i32) -> i32,
        up: impl FnOnce() -> i32,
    ) -> Result<TapTiming, DeviceError> {
        if self.from == self.to && self.duration_ms > u64::from(uma_core::ports::MAX_LONG_PRESS_MS)
        {
            return Err(DeviceError::PreContactRejected(
                "hold exceeds six seconds".into(),
            ));
        }
        if cancelled.load(Ordering::Acquire) {
            return Err(DeviceError::PreContactRejected("input cancelled".into()));
        }
        let start = Instant::now();
        check_sdk(
            "nemu_input_event_finger_touch_down",
            down(self.from.0, self.from.1),
        )?;
        let down_ms = start.elapsed().as_secs_f64() * 1000.0;
        // Every successful down needs an up, even if moving fails or the user pauses.
        let result = self.advance(cancelled, down);
        let release = Instant::now();
        check_sdk("nemu_input_event_finger_touch_up", up())?;
        let up_ms = release.elapsed().as_secs_f64() * 1000.0;
        result?;
        Ok(TapTiming {
            display_id,
            down_ms,
            up_ms,
            total_ms: down_ms + up_ms,
        })
    }

    fn advance(
        self,
        cancelled: &AtomicBool,
        mut move_to: impl FnMut(i32, i32) -> i32,
    ) -> Result<(), DeviceError> {
        let start = Instant::now();
        let duration = Duration::from_millis(self.duration_ms);
        if self.from == self.to {
            return hold_until(start + duration, cancelled);
        }
        let steps = (self.duration_ms / 16).clamp(4, 40) as u32;
        let settle_ms = crate::swipe::settle_ms(self.duration_ms);
        let move_dur = Duration::from_millis(self.duration_ms);
        for step in 1..=steps {
            hold_until(start + move_dur * step / steps, cancelled)?;
            let (x, y) = crate::swipe::position(self.from, self.to, step, steps, settle_ms > 0);
            check_sdk("nemu_input_event_finger_touch_down(move)", move_to(x, y))?;
        }
        if settle_ms > 0 {
            let settle_steps = 4u32;
            let settle_dur = Duration::from_millis(settle_ms);
            for step in 1..=settle_steps {
                hold_until(start + move_dur + settle_dur * step / settle_steps, cancelled)?;
                check_sdk(
                    "nemu_input_event_finger_touch_down(settle)",
                    move_to(self.to.0, self.to.1),
                )?;
            }
        }
        Ok(())
    }
}

fn hold_until(deadline: Instant, cancelled: &AtomicBool) -> Result<(), DeviceError> {
    while !cancelled.load(Ordering::Acquire) {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(());
        }
        std::thread::sleep(remaining.min(Duration::from_millis(25)));
    }
    Err(DeviceError::InputCancelled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_hold_releases_once_without_moves() {
        let cancelled = AtomicBool::new(false);
        let (mut downs, mut ups) = (0, 0);
        let result = Gesture::hold(1, 2, 6_000).perform(
            3,
            &cancelled,
            |_, _| {
                downs += 1;
                cancelled.store(true, Ordering::Release);
                0
            },
            || {
                ups += 1;
                0
            },
        );
        assert!(matches!(result, Err(DeviceError::InputCancelled)));
        assert!(!result.unwrap_err().is_definitive_pre_contact());
        assert_eq!((downs, ups), (1, 1));
    }

    #[test]
    fn oversized_or_cancelled_hold_never_touches_device() {
        for (ms, cancelled) in [(300_000, false), (50, true)] {
            let result = Gesture::hold(1, 2, ms).perform(
                3,
                &AtomicBool::new(cancelled),
                |_, _| unreachable!(),
                || unreachable!(),
            );
            assert!(result.unwrap_err().is_definitive_pre_contact());
        }
    }

    #[test]
    fn failed_move_still_releases_contact() {
        let mut released = false;
        let result = Gesture::swipe((0, 0), (100, 0), 0).perform(
            3,
            &AtomicBool::new(false),
            |x, _| if x == 0 { 0 } else { -1 },
            || {
                released = true;
                0
            },
        );
        assert!(matches!(
            result,
            Err(DeviceError::SdkError { code: -1, .. })
        ));
        assert!(released);
    }

    #[test]
    fn controlled_swipe_settles_at_endpoint_while_short_flick_stays_ballistic() {
        let record = |ms| {
            let mut pts = Vec::new();
            Gesture::swipe((10, 100), (10, 20), ms)
                .perform(0, &AtomicBool::new(false), |x, y| { pts.push((x, y)); 0 }, || 0)
                .unwrap();
            pts
        };
        let flick = record(120);
        assert_eq!(flick.iter().filter(|&&p| p == (10, 20)).count(), 1);
        let drag = record(320);
        assert!(drag.ends_with(&[(10, 20); 5]), "expected 1 final move + 4 settle holds: {drag:?}");
    }
}
