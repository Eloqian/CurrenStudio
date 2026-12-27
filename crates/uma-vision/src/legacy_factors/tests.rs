use super::*;
use uma_core::PixelFormat;

#[test]
fn all_one_to_three_horse_sums_decode_uniquely_and_illegal_amounts_stay_unknown() {
    let mut seen = std::collections::BTreeSet::new();
    for n in 1..=3u16 {
        for one in 0..=n {
            for two in 0..=n - one {
                let three = n - one - two;
                let base = 5 * one + 12 * two + 21 * three;
                assert!(seen.insert(base));
                assert_eq!(
                    decode(base),
                    Some((
                        n as u8,
                        (one + 2 * two + 3 * three).into(),
                        4 * one + 9 * two + 16 * three
                    ))
                );
            }
        }
    }
    assert_eq!(seen.len(), 19);
    for n in 0..=64 {
        assert_eq!(decode(n).is_some(), seen.contains(&n));
    }
}

fn fixture(width: u32, height: u32) -> (Frame, ViewportMapper, Vec<OcrTextBox>) {
    let m = ViewportMapper::from_size(width, height).unwrap();
    let mut pixels = vec![245; (width * height * 4) as usize];
    let label = |text: &str, r: AnchoredRegion| OcrTextBox {
        text: text.into(),
        confidence: 0.95,
        rect_px: r.pixels(&m).unwrap(),
    };
    let mut labels = vec![label("选择继承优俊少女", region(0.02, 0.127, 0.27, 0.148))];
    for (i, dx, color, gain) in [
        (0, 0., [36, 179, 247], 21),
        (1, 0., [255, 110, 178], 5),
        (2, -0.045, [36, 179, 247], 17),
        (2, 0.045, [255, 110, 178], 5),
        (3, 0., [255, 110, 178], 12),
    ] {
        let x = COLUMNS[i] + dx;
        let band = region(x - 0.043, 0.335, x + 0.043, 0.353);
        let r = band.pixels(&m).unwrap();
        for y in r.y..r.y + r.height {
            for x in r.x..r.x + r.width {
                let p = ((y * width + x) * 4) as usize;
                pixels[p..p + 3].copy_from_slice(&color);
            }
        }
        labels.push(label(&format!("+{gain}"), band));
    }
    for (x, limit) in COLUMNS.into_iter().zip([1716, 1504, 1517, 1509, 1300]) {
        labels.push(label(
            &format!("/{limit}"),
            region(x - 0.035, 0.397, x + 0.055, 0.410),
        ));
    }
    (
        Frame {
            width,
            height,
            bytes: pixels.into(),
            format: PixelFormat::Rgba8,
            frame_id: 1,
            captured_at_ms: 0,
        },
        m,
        labels,
    )
}

#[test]
fn two_complete_families_and_five_confirmed_caps_are_required_at_both_resolutions() {
    for (w, h) in [(720, 1280), (540, 960)] {
        let (f, m, boxes) = fixture(w, h);
        assert_eq!(observe(&f, &m, &boxes, None), Some([3, 1, 4, 2, 0]));
        for pos in 0..boxes.len() {
            let mut weak = boxes.clone();
            weak[pos].confidence = 0.89;
            assert_eq!(observe(&f, &m, &weak, None), None, "field {pos}");
            let mut missing = boxes.clone();
            missing.remove(pos);
            assert_eq!(observe(&f, &m, &missing, None), None, "field {pos}");
        }
        let mut bad = boxes.clone();
        bad[1].text = "+42".into();
        assert!(read(&f, &m, &bad, None).is_none());
        for value in ["/1301", "/1300x", "/300", "X1300"] {
            let mut bad = boxes.clone();
            bad.last_mut().unwrap().text = value.into();
            assert_eq!(observe(&f, &m, &bad, None), None);
        }
    }
}

#[test]
fn cap_allows_one_observed_arrow_glyph_and_four_digits() {
    for (label, limit) in [("W1609", 1609), ("V1632", 1632), ("↑1517", 1517)] {
        assert_eq!(cap(label), Some(limit));
    }
    for label in ["WW1609", "X1632", "1300x", "16W32"] { assert_eq!(cap(label), None); }
}

/// Limits of the career of 24 December, 20:54, whose parents page read 3, 1, 4, 2 and 0.
#[test]
fn the_limits_of_a_career_name_the_parents_or_nothing() {
    assert_eq!(stars_from_caps([1716, 1504, 1517, 1509, 1300]), Some([3, 1, 4, 2, 0]));
    // Six 3-star horses, and a limit that no set of six explains.
    assert_eq!(stars_from_caps([1796, 1500, 1500, 1500, 1300]), Some([18, 0, 0, 0, 0]));
    assert_eq!(stars_from_caps([1716, 1504, 1517, 1509, 1301]), None);
    assert_eq!(stars_from_caps([1700, 1500, 1500, 1500, 1300]), None);
}
