use super::{ObservedControls, ScenarioContext, footer_button, summary_button, trainee};
use crate::scenarios::{ListSwipe, TraineeGrid};
use uma_brain::GameCatalog;
use uma_core::{Frame, SceneId, ViewportMapper};
use uma_vision::card_matcher::{TRAINEE_COLUMNS, scan_trainee_grid};
use uma_vision::{CardSignatureIndex, is_white_button};

pub(super) fn bind(
    ctx: &mut ScenarioContext<'_>,
    frame: &Frame,
    mapper: &ViewportMapper,
    controls: &ObservedControls,
    catalog: Option<&GameCatalog>,
    index: Option<&CardSignatureIndex>,
) {
    let scene = ctx.screen.scene;
    let boxes = &controls.prep_ocr_boxes;
    let header = controls
        .observed_uma_id
        .and_then(|id| u32::try_from(id).ok())
        .filter(|&id| id > 0)
        .or_else(|| trainee::identify(scene, catalog?, frame, mapper, boxes, None));
    let prep = &mut ctx.prep;
    prep.observed_trainee_id = trainee::corroborate(scene, header, frame, mapper, index);
    prep.confirm_button = controls.continue_button;
    if scene == SceneId::PrepConfirm {
        prep.cancel_button = footer_button(frame, mapper, boxes, &["取消"], is_white_button);
        return;
    }
    if ctx.config.prep.preserve_current_parents_and_deck {
        prep.confirm_button = summary_button(frame, mapper, boxes, &["继续", "下一步"]);
        return;
    }
    let (Some(want), Some(index)) = (ctx.config.prep.trainee_id, index) else {
        return;
    };
    if prep.observed_trainee_id == Some(want) {
        return;
    }

    let grid = scan_trainee_grid(frame, mapper, index);
    if grid.cells.is_empty() {
        return;
    }
    let mut hits: Vec<_> = grid.cells.iter().enumerate().filter(|(_, c)| c.card_id == Some(want)).collect();
    hits.sort_by(|(_, a), (_, b)| b.score.total_cmp(&a.score));
    let swipe = grid.scroll_swipe;
    prep.trainee_grid = Some(TraineeGrid {
        hits: hits.into_iter().map(|(place, c)| (place, c.center)).collect(),
        unread: grid.cells.iter().any(|c| c.card_id.is_none()),
        page: grid.page_signature,
        top: grid.top,
        later: ListSwipe { from: swipe.from, to: swipe.to, duration_ms: swipe.duration_ms },
        // Every swipe moves the list by more than one row.
        page_limit: u8::try_from(index.entries.len().div_ceil(TRAINEE_COLUMNS)).unwrap_or(u8::MAX),
    });
}

#[cfg(test)]
pub(super) mod tests;
