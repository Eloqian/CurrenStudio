use super::measure;
use crate::{ShortenState, SkipSpeedState};
use uma_core::{AnchorZone, Frame, ViewportMapper};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CareerBarChrome {
    pub active_log_menu: bool,
    pub menu_tap: Option<(i32, i32)>,
    pub skip: Option<SkipSpeedState>,
    pub skip_tap: Option<(i32, i32)>,
    pub shorten: Option<ShortenState>,
    pub shorten_tap: Option<(i32, i32)>,
}

/// Green pills can remain visible during fades. Only the two ink anchors prove
/// interactivity, and a white pill also needs its own label.
pub fn probe_career_bar(frame: &Frame, mapper: &ViewportMapper) -> Option<CareerBarChrome> {
    read_career_bar(frame, mapper).and_then(|(bar, _)| bar)
}

/// A dimmed log/menu can identify the dialogue strip without authorizing its buttons.
pub(super) fn read_career_bar(frame: &Frame, mapper: &ViewportMapper) -> Option<(Option<CareerBarChrome>, bool)> {
    let bottom = |roi| measure(frame, mapper, roi, AnchorZone::Bottom);
    let log = bottom([0.715, 0.938, 0.815, 0.990])?;
    let menu = bottom([0.845, 0.938, 0.945, 0.990])?;
    let log_menu_ink = log.brown >= 0.09 && menu.brown >= 0.08;
    let active_log_menu = log_menu_ink && log.white >= 0.65 && menu.white >= 0.65;
    let pill = bottom([0.255, 0.958, 0.460, 0.992])?;
    let short = bottom([0.475, 0.958, 0.685, 0.992])?;
    let off = log_menu_ink
        && pill.white >= 0.45
        && pill.bright_green < 0.10
        && bottom([0.270, 0.960, 0.370, 0.990])?.brown >= 0.08
        && bottom([0.405, 0.962, 0.445, 0.988])?.brown >= 0.08;
    let skip = if pill.bright_green >= 0.45 && bottom([0.380, 0.962, 0.405, 0.988])?.white >= 0.08 {
        let right = bottom([0.408, 0.962, 0.435, 0.988])?;
        if right.white >= 0.08 {
            Some(SkipSpeedState::TwoX)
        } else if right.white < 0.04 && right.dark_green >= 0.08 {
            Some(SkipSpeedState::OneX)
        } else {
            None
        }
    } else if active_log_menu && off {
        Some(SkipSpeedState::Off)
    } else {
        None
    };
    let shorten = if short.bright_green >= 0.45 {
        Some(ShortenState::On)
    } else if active_log_menu
        && short.white >= 0.45
        && short.bright_green < 0.10
        && bottom([0.505, 0.960, 0.650, 0.990])?.brown >= 0.08
    {
        Some(ShortenState::Off)
    } else {
        None
    };
    let bar = (active_log_menu || skip.is_some() || shorten.is_some()).then_some(CareerBarChrome {
        active_log_menu,
        menu_tap: active_log_menu.then_some(menu.center),
        skip,
        skip_tap: skip.filter(|_| active_log_menu).map(|_| pill.center),
        shorten,
        shorten_tap: shorten.map(|_| short.center),
    });
    Some((bar, off && !active_log_menu))
}
