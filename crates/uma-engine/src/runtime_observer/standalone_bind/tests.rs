use super::*;
use crate::{DefaultFrameObserver, StandaloneObservation};
use uma_core::PixelFormat;

fn region(corners: [f64; 4]) -> AnchoredRegion {
    AnchoredRegion { corners, zone: AnchorZone::Scale }
}

fn bind(
    scene: SceneId,
    layout: &StandaloneSceneLayout,
    boxes: &[OcrTextBox],
    gutter: u8,
    thumb: bool,
) -> StandaloneObservation {
    let (w, h) = (180, 320);
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let mut bytes = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let rgb = if x > w * 3 / 4 {
                if thumb && y < h / 3 { [123, 121, 140] } else { [gutter; 3] }
            } else if y < h / 3 {
                [30, 210, 40]
            } else {
                [10; 3]
            };
            bytes.extend_from_slice(&rgb);
            bytes.push(255);
        }
    }
    let frame = Frame {
        frame_id: 1,
        width: w,
        height: h,
        format: PixelFormat::Rgba8,
        captured_at_ms: 1,
        bytes: bytes.into(),
    };
    let mut controls = ObservedControls::default();
    populate_standalone(
        &StandaloneBindCtx {
            scene,
            layout: Some(layout),
            end_of_roster: None,
            expected_legacy_rows: 0,
            scanned_rows: &[],
            frame: &frame,
            mapper: &mapper,
            boxes,
            confidence: 0.9,
        },
        &mut controls,
    );
    controls.standalone
}

fn label(region: AnchoredRegion, s: &str) -> OcrTextBox {
    OcrTextBox {
        rect_px: region.pixels(&ViewportMapper::from_size(180, 320).unwrap()).unwrap(),
        confidence: 1.0,
        text: s.into(),
    }
}

#[test]
fn calibrated_roster_boundaries() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    let shipped = DefaultFrameObserver::load_layouts_from_dir(&root).unwrap();
    let mut st = shipped.layouts[&SceneId::ClubMembers].standalone.clone().unwrap();
    let mut boxes: Vec<_> = st
        .member_rows
        .iter()
        .enumerate()
        .flat_map(|(i, r)| [label(r.key_region, &format!("row-{i}")), label(r.value_region, "42")])
        .collect();
    let scan = |st: &StandaloneSceneLayout, boxes: &[OcrTextBox], color, thumb| {
        bind(SceneId::ClubMembers, st, boxes, color, thumb)
    };
    let unknown = scan(&st, &boxes, 245, false);
    assert!(!unknown.last_members_page && unknown.next_members.is_none());
    st.members_scrollbar = Some(region([0.85, 0.1, 0.95, 0.9]));
    let single = scan(&st, &boxes, 245, false);
    assert!(single.last_members_page && single.next_members.is_none());
    assert_eq!(single.members.len(), st.member_rows.len());
    let obscured = scan(&st, &boxes, 208, false);
    assert!(!obscured.last_members_page && obscured.next_members.is_none());
    let first = scan(&st, &boxes, 208, true);
    assert!(first.next_members.is_some() && !first.last_members_page);
    boxes.remove(3);
    for (color, thumb) in [(208, true), (245, false)] {
        let partial = scan(&st, &boxes, color, thumb);
        assert!(partial.next_members.is_none() && !partial.last_members_page && partial.members.is_empty());
    }
}
