//! Home overlay evidence for the navigation observer after modal OCR.

use uma_core::{AnchorZone, Frame, ViewportMapper};
use crate::{AnchoredRegion, is_green_button, is_white_button};

/// True when a centered white or green modal button occupies the lower Home overlay band.
pub fn has_home_bottom_modal_button(frame: &Frame, mapper: &ViewportMapper) -> bool {
    AnchoredRegion {
        corners: [0.30, 0.89, 0.70, 0.955],
        zone: AnchorZone::Bottom,
    }
    .pixels(mapper)
    .is_some_and(|r| is_white_button(frame, r) || is_green_button(frame, r))
}
