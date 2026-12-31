//! The mood badge follows the right end of the energy strip. Keep the
//! calibrated colour field intact and translate it by the observed extension.
use super::HudLayout;
use crate::{color_probe::dominant, region::Crop};
use uma_core::{AnchorZone, Frame, ViewportMapper};

impl HudLayout {
    pub(super) fn read_mood(
        &self,
        frame: &Frame,
        mapper: &ViewportMapper,
        energy_width: Option<u32>,
    ) -> Option<u8> {
        let mood = self.mood_indicator.as_ref()?;
        let mut rect = mood.region.pixels(mapper)?;
        if mood.region.zone == AnchorZone::Top {
            let meter = self.energy_bar.as_ref().map(|bar| bar.region)
                .or_else(|| self.mood_preview.as_ref().map(|bar| bar.region));
            if let Some(region) = meter.filter(|bar| bar.zone == AnchorZone::Top)
                && let Some(base) = region.pixels(mapper)
                && rect.x >= base.x + base.width
            {
                // An unbounded patch is not a measured cap. In particular,
                // never search the surrounding artwork for a plausible hue.
                let width = energy_width.or_else(|| {
                    self.mood_preview.as_ref()?.strip(frame, mapper).map(|c| c.rect().width)
                })?;
                rect.x += width.checked_sub(base.width)?;
                if rect.x + rect.width > mapper.stage.x + mapper.stage.width {
                    return None;
                }
            }
        }
        dominant(&Crop::new(frame, rect)?, &mood.colors).map(|i| i as u8 + 1)
    }
}
