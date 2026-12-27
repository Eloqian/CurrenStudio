//! Career speed states and the settled race chevron probe.
use crate::{
    OcrTextBox,
    chrome::{
        measure,
        playback::{SLOT_A, SLOT_B},
    },
};
use uma_core::{AnchorZone, Frame, ViewportMapper};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipSpeedState {
    Off,
    OneX,
    TwoX,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortenState {
    Off,
    On,
}

/// Only for settled race context. The standalone cutscene icon has a separate probe.
pub fn probe_in_race_skip_button(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) -> Option<(i32, i32)> {
    const EXCLUSIONS: &[&str] = &[
        "训练",
        "主页面",
        "技能获取",
        "赛事一览",
        "开始养成",
        "选择剧本",
        "因子",
        "菜单",
        "强化编成",
        "返回",
        "记录",
        "扭蛋",
        "故事",
        "竞赛",
    ];
    if boxes.iter().any(|b| b.confident_text(0.80).is_some_and(|t| EXCLUSIONS.iter().any(|e| t.contains(e)))) {
        return None;
    }
    for corners in [SLOT_A, SLOT_B] {
        let m = measure(frame, mapper, corners, AnchorZone::Bottom)?;
        if (0.08..=0.55).contains(&m.white) && m.brown >= 0.08 && m.bright_green < 0.15 {
            return Some(m.center);
        }
    }
    None
}
