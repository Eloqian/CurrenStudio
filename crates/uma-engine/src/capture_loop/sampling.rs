use uma_core::{Frame, PixelFormat};

/// Sample cell centers in both axes so common row strides cannot alias the
/// left edge. Normalize the two capture formats and ignore alpha.
pub(crate) fn sampled_frame_hash(frame: &Frame) -> u64 {
    let width = frame.width as usize;
    let height = frame.height as usize;
    let channels = frame.channels();
    let mut hash = 0xcbf2_9ce4_8422_2325 ^ (u64::from(frame.height) << 32) ^ u64::from(frame.width);
    if frame.expected_byte_len() != Some(frame.bytes.len()) {
        return hash;
    }
    let centers = |span: usize, limit: usize| {
        let n = span.min(limit);
        (0..n).map(move |i| (2 * i + 1) * span / (2 * n))
    };
    for y in centers(height, 48) {
        for x in centers(width, 32) {
            let i = (y * width + x) * channels;
            let (a, g, b) = (frame.bytes[i], frame.bytes[i + 1], frame.bytes[i + 2]);
            let rgb = match frame.format {
                PixelFormat::Rgba8 => [a, g, b, 0],
                PixelFormat::Bgr8 => [b, g, a, 0],
            };
            hash ^= u64::from(u32::from_le_bytes(rgb));
            hash = hash.wrapping_mul(0x100_0000_01b3);
        }
    }
    hash
}

#[test]
fn preview_and_recovery_sample_right_side_green_and_blue() {
    let mut frame = Frame {
        frame_id: 1,
        width: 288,
        height: 512,
        captured_at_ms: 1,
        format: PixelFormat::Rgba8,
        bytes: vec![0; 288 * 512 * 4].into(),
    };
    let base = sampled_frame_hash(&frame);
    for channel in [1, 2, 3] {
        let mut pixels = vec![0; frame.bytes.len()];
        for y in 240..270 {
            for x in 250..280 {
                pixels[(y * 288 + x) * 4 + channel] = 240;
            }
        }
        frame.bytes = pixels.into();
        assert_eq!(sampled_frame_hash(&frame) == base, channel == 3);
    }
    frame.format = PixelFormat::Bgr8;
    frame.bytes = vec![0; 288 * 512 * 3].into();
    assert_eq!(sampled_frame_hash(&frame), base);
}
