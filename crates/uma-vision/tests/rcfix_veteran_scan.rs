use uma_core::{Frame, PixelFormat, StageRect, ViewportMapper};
use uma_vision::{ObservedVeteranScreen, OcrTextBox, observe_veteran_screen};

#[test]
fn veteran_rank_requires_agreement_among_confident_boxes_in_each_cell() {
    let frame = Frame {
        frame_id: 1,
        width: 180,
        height: 320,
        captured_at_ms: 0,
        format: PixelFormat::Rgba8,
        bytes: [180, 180, 180, 255].repeat(180 * 320).into(),
    };
    let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
    let label = |text: &str, x, y| OcrTextBox {
        text: text.into(),
        confidence: 0.97,
        rect_px: StageRect {
            x,
            y,
            width: 16,
            height: 10,
        },
    };
    let boxes = [
        label("选择移籍", 72, 12),
        label("A", 20, 80),
        label("UF", 77, 80),
        label(" UF ", 77, 96),
        label("A", 130, 80),
        label("UF", 130, 96),
        label("UF", 20, 144),
        label("A", 20, 160),
        label("A", 77, 144),
        OcrTextBox {
            confidence: 0.70,
            ..label("UF", 77, 160)
        },
    ];
    let Some(ObservedVeteranScreen::TransferSelect { rows, .. }) =
        observe_veteran_screen(&frame, &mapper, &boxes)
    else {
        panic!("expected transfer grid");
    };
    assert_eq!(rows[0].rank_text.as_deref(), Some("A"));
    assert_eq!(rows[1].rank_text.as_deref(), Some("UF"));
    assert_eq!(rows[2].rank_text, None);
    assert_eq!(rows[3].rank_text, None);
    assert_eq!(rows[4].rank_text.as_deref(), Some("A"));
    assert_eq!(rows[5].rank_text, None);
}
