//! Resolve the shared green prep banner by its title, independently of template scores.
use crate::{AnchoredRegion, OcrTextBox};
use uma_core::{AnchorZone, Frame, SceneId, ViewportMapper};

/// The short legacy title and the shared display settings dialog need roster evidence.
/// Conflicting page titles during an animation do not identify the foreground page.
pub fn classify_prep_header_ocr(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) -> Option<SceneId> {
    use SceneId::*;
    let band = AnchoredRegion {
        corners: [0.0, 0.0, 1.0, 0.17],
        zone: AnchorZone::Top,
    }
    .crop(frame, mapper)?
    .rect();
    let has = |words: &[&str]| {
        boxes.iter().any(|b| {
            b.centered_in(mapper.stage)
                && b.confident_text(0.85)
                    .is_some_and(|t| words.iter().any(|word| t.contains(word)))
        })
    };
    let mut page = None;
    for title in boxes
        .iter()
        .filter(|b| b.centered_in(band))
        .filter_map(|b| b.confident_text(0.85))
    {
        let scene = match title.split_whitespace().collect::<String>().as_str() {
            "选择剧本" | "剧本选择" => PrepScenario,
            "选择养成优俊少女" | "选择育成优俊少女" | "养成优俊少女选择" => {
                PrepTrainee
            }
            "选择继承优俊少女" | "继承优俊少女选择" => PrepLegacy,
            "选择继承" if has(&["契合度"]) => PrepLegacy,
            "显示设置" if has(&["基础能力", "蓝因子", "适应性", "固有", "契合度", "继承"]) => {
                PrepLegacy
            }
            "协助卡编成"
            | "选择协助卡"
            | "选择好友协助卡"
            | "选择好友"
            | "协助卡选择"
            | "编制协助卡" => PrepDeck,
            "最终确认" | "开始养成确认" => PrepConfirm,
            _ => continue,
        };
        if page
            .replace(scene)
            .is_some_and(|previous| previous != scene)
        {
            return None;
        }
    }
    page
}
