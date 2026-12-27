//! Both transports follow a controlled drag with a stationary contact. Short
//! flicks retain their release velocity.

/// Added after the movement. The game's lists keep the drag's smoothed speed and
/// coast on with it: after 140 ms a 262 px drag moved the list 310 px over 1.5 s.
/// The speed falls about tenfold every 230 ms.
pub(crate) fn settle_ms(duration_ms: u64) -> u64 {
    if duration_ms >= 300 { 450 } else { 0 }
}

pub(crate) fn position(from: (i32, i32), to: (i32, i32), step: u32, steps: u32, controlled: bool) -> (i32, i32) {
    let t = f64::from(step) / f64::from(steps);
    // Identical stationary events may be coalesced. A controlled drag must
    // already have near-zero velocity on its last distinct movement.
    let t = if controlled { t * t * (3.0 - 2.0 * t) } else { t };
    let interpolate = |a, b| (f64::from(a) * (1. - t) + f64::from(b) * t).round() as i32;
    (interpolate(from.0, to.0), interpolate(from.1, to.1))
}

#[test]
fn controlled_drag_decelerates_without_changing_distance_or_flick_velocity() {
    let sample = |step, drag| position((0, 784), (0, 0), step, 32, drag).1;
    assert_eq!((sample(0, true), sample(16, true), sample(32, true)), (784, 392, 0));
    assert!(sample(31, true) <= 3);
    assert!(sample(31, false) >= 24);
    assert!((1..=32).all(|step| sample(step, true) <= sample(step - 1, true)));
}
