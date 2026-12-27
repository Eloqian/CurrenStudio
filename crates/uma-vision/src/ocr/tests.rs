use super::*;
use uma_core::PixelFormat;

fn capture(id: u64, center: u8) -> Frame {
    let mut bytes = vec![0; 720 * 1280 * 4];
    bytes[(640 * 720 + 360) * 4 + 1] = center;
    Frame {
        frame_id: id,
        width: 720,
        height: 1280,
        format: PixelFormat::Rgba8,
        captured_at_ms: 10,
        bytes: bytes.into(),
    }
}

fn line(rect: StageRect) -> Result<Option<OcrTextBox>, OcrError> {
    Ok(Some(OcrTextBox {
        text: rect.y.to_string(),
        confidence: 1.0,
        rect_px: rect,
    }))
}

fn regions() -> Vec<StageRect> {
    (1..=4)
        .map(|y| StageRect {
            x: 1,
            y,
            width: 8,
            height: 1,
        })
        .collect()
}

/// 25 December, 23:28: 更改 under a borrowed parent came in two boxes, so the slot counted as empty.
#[test]
fn a_word_cut_between_its_two_characters_is_one_again() {
    let word = |text: &str, x, y, width, height| OcrTextBox { text: text.into(), confidence: 1.0, rect_px: StageRect { x, y, width, height } };
    let mut boxes = vec![
        word("改", 190, 880, 29, 23), word("出借", 97, 824, 42, 24), word("更改", 501, 878, 60, 27), word("更", 164, 880, 27, 23),
    ];
    rejoin_words(&mut boxes);
    assert_eq!(boxes, [word("出借", 97, 824, 42, 24), word("更改", 501, 878, 60, 27), word("更改", 164, 880, 55, 23)]);
    // Letters, characters apart, and characters of two lines stay as they are.
    let apart = vec![
        word("A", 10, 10, 20, 20), word("速", 30, 10, 20, 20), word("耐", 60, 10, 20, 20), word("力", 30, 31, 20, 20), word("毅", 50, 18, 20, 20),
    ];
    let mut same = apart.clone();
    rejoin_words(&mut same);
    assert_eq!(same, apart);
}

#[test]
fn identical_ids_and_left_edges_cannot_replay_center_text() {
    let first = capture(1, 41);
    let second = capture(1, 42);
    let result = OcrFrameResult::read_regions(regions(), line);
    let cache = CachedRead::complete(&first, &result).unwrap();
    assert!(cache.matches(&first.clone()));
    assert!(!cache.matches(&second));
    assert!(!cache.matches(&Frame {
        frame_id: 2,
        ..first
    }));
}

#[test]
fn reuse_requires_rediscovery_and_full_pixel_equality_in_the_same_rect() {
    let first = capture(1, 41);
    let rect = StageRect { x: 355, y: 635, width: 11, height: 11 };
    let neighbour = StageRect { x: 366, ..rect };
    let result = OcrFrameResult::read_regions(vec![rect, neighbour], line);
    let previous = CachedRead::complete(&first, &result).unwrap();
    let changed = capture(2, 42);
    assert_eq!(previous.unchanged_line(&changed, rect), None);
    assert_eq!(previous.unchanged_line(&changed, neighbour), line(neighbour).unwrap());
    assert_eq!(previous.unchanged_line(&changed, StageRect { x: 367, ..rect }), None);
    let mut same = capture(3, 41);
    assert_eq!(previous.unchanged_line(&same, rect), line(rect).unwrap());
    Arc::make_mut(&mut same.bytes)[(645 * 720 + 365) * 4 + 2] = 1;
    assert_eq!(previous.unchanged_line(&same, rect), None);
    same.format = PixelFormat::Bgr8;
    assert_eq!(previous.unchanged_line(&same, neighbour), None);
}

#[test]
fn partial_and_failed_passes_are_uncacheable_but_blank_success_is_complete() {
    let frame = capture(1, 41);
    let fail = || Err(OcrError::Invalid("failed line"));
    let partial =
        OcrFrameResult::read_regions(regions(), |r| if r.y == 3 { fail() } else { line(r) });
    assert_eq!(partial.failed_regions, 1);
    assert_eq!(
        partial
            .boxes
            .iter()
            .map(|b| b.text.as_str())
            .collect::<Vec<_>>(),
        ["1", "2", "4"]
    );
    let failed = OcrFrameResult::read_regions(regions(), |_| fail());
    assert_eq!(failed.failed_regions, 4);
    for result in [partial, failed] {
        assert!(!result.complete);
        assert!(CachedRead::complete(&frame, &result).is_none());
    }
    let blank = OcrFrameResult::read_regions(regions(), |_| Ok(None));
    assert!(blank.boxes.is_empty() && blank.complete);
    assert!(CachedRead::complete(&frame, &blank).is_some());
    let fresh = capture(2, 42);
    let success = OcrFrameResult::read_regions(regions(), line);
    assert_eq!(success.boxes.len(), 4);
    assert!(
        CachedRead::complete(&fresh, &success)
            .unwrap()
            .matches(&fresh)
    );
}
