//! Pages of the game's own automatic career.
use super::*;
use uma_vision::official_auto::{self, OfficialPage};

pub(crate) const OFFICIAL_SUBPAGE: u16 = 0xF680;

impl RuntimeController {
    /// The daily tasks pass other pages with a remaining time.
    fn may_show_official(&self) -> bool {
        self.daily.is_none() && self.standalone.is_none()
    }

    pub(crate) fn official_dialog(
        &self, frame: &Frame, mapper: &ViewportMapper, boxes: &[uma_vision::OcrTextBox],
    ) -> Option<OfficialPage> {
        self.may_show_official().then(|| official_auto::dialog(frame, mapper, boxes)).flatten()
    }

    /// Only for a picture that shows no other page.
    pub(crate) fn official_running(
        &self, frame: &Frame, mapper: &ViewportMapper, boxes: &[uma_vision::OcrTextBox],
    ) -> Option<OfficialPage> {
        self.may_show_official().then(|| official_auto::running_page(frame, mapper, boxes)).flatten()
    }
}
