use super::*;
pub(in crate::runtime_observer) fn next_page_scroll(
    frame: &Frame,
    mapper: &ViewportMapper,
    viewport: Option<AnchoredRegion>,
    scrollbar: Option<AnchoredRegion>,
) -> (Option<ScrollGesture>, bool) {
    let Some(bar_reg) = scrollbar else {
        return (None, false);
    };
    let bar = probe_skill_scrollbar(frame, mapper, Some(bar_reg));
    match bar.effective_state() {
        ScrollbarState::NoBar
        | ScrollbarState::Bar {
            at_bottom: true, ..
        } => return (None, true),
        ScrollbarState::Unknown => return (None, false),
        ScrollbarState::Bar {
            at_bottom: false, ..
        } => {}
    }
    let gesture = viewport.and_then(|vp| vp.pixels(mapper)).map(|r| {
        let x = (r.x + r.width / 2) as i32;
        ScrollGesture {
            from: (x, (r.y + r.height * 82 / 100) as i32),
            to: (x, (r.y + r.height * 22 / 100) as i32),
            duration_ms: 420,
        }
    });
    (gesture, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scrollbar_evidence() {
        let region = AnchoredRegion {
            corners: [0.0, 0.0, 1.0, 1.0],
            zone: AnchorZone::Scale,
        };
        let mapper = ViewportMapper::from_size(180, 320).unwrap();
        for (level, last) in [(240, true), (200, false), (0, false)] {
            let frame = Frame {
                width: 180,
                height: 320,
                format: uma_core::PixelFormat::Rgba8,
                frame_id: 1,
                captured_at_ms: 0,
                bytes: [level, level, level, 255].repeat(180 * 320).into(),
            };
            assert_eq!(
                next_page_scroll(&frame, &mapper, None, Some(region)).1,
                last
            );
            assert!(!next_page_scroll(&frame, &mapper, None, None).1)
        }
    }
}
