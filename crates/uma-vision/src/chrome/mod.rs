//! Shared, input-free observations of the career HUD and foreground overlays.
use crate::{
    AnchoredRegion,
    color_probe::{HsvRange, hsv, samples},
};
use uma_core::{AnchorZone, Frame, StageRect, ViewportMapper};

pub mod career_bar;
pub mod modal_header;
pub mod playback;

pub use career_bar::{CareerBarChrome, probe_career_bar};
pub use modal_header::{ModalHeaderHit, ModalHeaderKind, detect_modal_header};
pub use playback::{probe_cutscene_skip, probe_dialogue_bubble};
pub(crate) use playback::{SLOT_ARENA, skip_icon, skip_icon_at};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChromeFacts {
    pub modal_header: Option<ModalHeaderHit>,
    pub career_bar: Option<CareerBarChrome>,
    pub cutscene_skip: Option<(i32, i32)>,
    pub dialogue_bubble: Option<(i32, i32)>,
}

impl ChromeFacts {
    pub fn clear_career_bar(&self) -> Option<&CareerBarChrome> {
        self.career_bar.as_ref().filter(|bar| self.modal_header.is_none() && bar.active_log_menu)
    }
}

pub fn probe_chrome(frame: &Frame, mapper: &ViewportMapper) -> ChromeFacts {
    if mapper.is_full_width_landscape() {
        return ChromeFacts::default();
    }
    let (career_bar, dimmed) = career_bar::read_career_bar(frame, mapper).unwrap_or_default();
    ChromeFacts {
        modal_header: detect_modal_header(frame, mapper),
        career_bar,
        cutscene_skip: probe_cutscene_skip(frame, mapper),
        dialogue_bubble: playback::dialogue_with_bar(frame, mapper, career_bar, dimmed),
    }
}

const SAMPLES_TOTAL: f32 = 512.0;

pub(crate) struct Metrics {
    pub(crate) bright_green: f32,
    pub(crate) dark_green: f32,
    pub(crate) white: f32,
    pub(crate) brown: f32,
    pub(crate) center: (i32, i32),
}

fn rect_center(r: StageRect) -> (i32, i32) {
    (r.x.saturating_add(r.width / 2) as i32, r.y.saturating_add(r.height / 2) as i32)
}

pub(crate) fn measure(
    frame: &Frame,
    mapper: &ViewportMapper,
    corners: [f64; 4],
    zone: AnchorZone,
) -> Option<Metrics> {
    const BRIGHT_GREEN: HsvRange =
        HsvRange { hue_deg: [65.0, 125.0], saturation: [0.45, 1.0], value: [0.65, 1.0] };
    const DARK_GREEN: HsvRange = HsvRange { hue_deg: [65.0, 125.0], saturation: [0.45, 1.0], value: [0.25, 0.65] };
    const WHITE: HsvRange = HsvRange { hue_deg: [0.0, 360.0], saturation: [0.0, 0.22], value: [0.80, 1.0] };
    const BROWN: HsvRange = HsvRange { hue_deg: [15.0, 45.0], saturation: [0.35, 1.0], value: [0.18, 0.72] };

    let region = AnchoredRegion { corners, zone };
    let crop = region.crop(frame, mapper)?;
    let (mut bg, mut dg, mut w, mut br) = (0u32, 0u32, 0u32, 0u32);
    for rgb in samples(&crop) {
        let c = hsv(rgb);
        bg += u32::from(BRIGHT_GREEN.contains(c));
        dg += u32::from(DARK_GREEN.contains(c));
        w += u32::from(WHITE.contains(c));
        br += u32::from(BROWN.contains(c));
    }
    Some(Metrics {
        bright_green: bg as f32 / SAMPLES_TOTAL,
        dark_green: dg as f32 / SAMPLES_TOTAL,
        white: w as f32 / SAMPLES_TOTAL,
        brown: br as f32 / SAMPLES_TOTAL,
        center: rect_center(crop.rect()),
    })
}
