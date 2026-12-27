use super::*;
use crate::skill_scan::ScrollbarState;

/// Optional calibration kept separate so existing FactorResultLayout literals stay valid.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FactorListLayout {
    #[serde(default)]
    pub expand: Option<ButtonSpec>,
    #[serde(default)]
    pub scrollbar: Option<AnchoredRegion>,
    #[serde(default)]
    pub scroll_strip: Option<AnchoredRegion>,
    #[serde(default)]
    pub swipe_ms: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactorScroll {
    pub from: (i32, i32),
    pub to: (i32, i32),
    pub duration_ms: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactorViewport {
    pub expand_tap: Option<(i32, i32)>,
    pub scroll: Option<FactorScroll>,
    pub at_top: Option<bool>,
    /// No positive bottom evidence on a full viewport without a readable thumb.
    pub at_bottom: Option<bool>,
}

impl FactorListLayout {
    pub(super) fn observe(
        &self,
        frame: &Frame,
        mapper: &ViewportMapper,
        boxes: &[OcrTextBox],
        short: bool,
    ) -> FactorViewport {
        let expand_tap = self
            .expand
            .as_ref()
            .and_then(|b| probe_button(frame, mapper, b, boxes, 0.90))
            .map(|hit| (hit.tap_center.0 as i32, hit.tap_center.1 as i32));
        let bar = self
            .scrollbar
            .map(|r| crate::probe_skill_scrollbar(frame, mapper, Some(r)).effective_state());
        let (at_top, at_bottom) = match bar {
            Some(ScrollbarState::Bar { at_top, at_bottom }) => (Some(at_top), Some(at_bottom)),
            Some(ScrollbarState::NoBar) if expand_tap.is_none() => (Some(true), Some(true)),
            None if short && expand_tap.is_none() => (Some(true), Some(true)),
            _ => (None, None),
        };
        let scroll = self.scroll_strip.and_then(|r| {
            let rect = r.crop(frame, mapper)?.rect();
            let x = rect_center_i32(rect).0;
            let y = rect.y as i32;
            let bottom = y + i32::try_from(rect.height).ok()? - 1;
            let duration_ms = self.swipe_ms.filter(|&ms| ms > 0)?;
            (bottom > y).then_some(FactorScroll {
                from: (x, bottom),
                to: (x, y),
                duration_ms,
            })
        });
        FactorViewport {
            expand_tap,
            scroll,
            at_top,
            at_bottom,
        }
    }
}
