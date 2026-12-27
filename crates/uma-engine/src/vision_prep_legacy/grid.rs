//! The portraits of the parent picker and of its filter for the unique skill.
use super::*;
use crate::scenarios::PrepObservation;
use uma_vision::card_matcher::{
    PortraitGrid, identify_portrait, match_portrait, portrait_signature,
};

pub(super) const ROSTER: PortraitGrid = PortraitGrid {
    bounds: AnchoredRegion {
        corners: [0.04, 0.56, 0.96, 0.845],
        zone: AnchorZone::Scale,
    },
    columns: 5,
    rows: 3,
    inset: [0.09, 0.055],
};

pub(super) const UNIQUE: PortraitGrid = PortraitGrid {
    bounds: AnchoredRegion {
        corners: [0.05, 0.18, 0.95, 0.78],
        zone: AnchorZone::Scale,
    },
    rows: 6,
    ..ROSTER
};

struct Portrait {
    position: usize,
    id: Option<u32>,
    center: (i32, i32),
    selected: bool,
}

fn portraits(
    grid: PortraitGrid,
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    index: Option<&CardSignatureIndex>,
) -> Vec<Portrait> {
    let mut portraits = Vec::new();
    let outer = PortraitGrid {
        inset: [0.0; 2],
        ..grid
    };
    for row in 0..grid.rows {
        for col in 0..grid.columns {
            let art = grid.cell(row, col);
            let Some(vector) = portrait_signature(frame, mapper, art) else {
                continue;
            };
            let id = index
                .and_then(|i| identify_portrait(i, &vector))
                .map(|(id, _)| id);
            let [x0, y0, x1, y1] = outer.cell(row, col).corners;
            let [left, _, right, _] = art.corners;
            let selected = boxes.iter().any(|b| {
                in_scale(b, mapper, [x0, y0, x1, y1])
                    && matches!(b.confident_text(0.85), Some("已选择" | "已选中" | "选择中"))
            }) || [[x0, y0, left, y1], [right, y0, x1, y1]]
                .into_iter()
                .all(|r| scale_hsv_ratios(frame, mapper, r).0 >= 0.40);
            portraits.push(Portrait {
                position: usize::from(row * grid.columns + col),
                id,
                center: Geo::to_point(mapper, (x0 + x1) / 2.0, (y0 + y1) / 2.0),
                selected,
            });
        }
    }
    portraits
}

pub(super) fn bind_roster(obs: &mut PrepObservation, frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) {
    let mut selected = Vec::new();
    for p in portraits(ROSTER, frame, mapper, boxes, None) {
        if p.position != obs.legacy_candidates.len() {
            // A missed place must never renumber the later ones.
            break;
        }
        if p.selected {
            selected.push(p.position);
        }
        obs.legacy_candidates.push(p.center);
    }
    if let [place] = selected[..] {
        obs.legacy_highlight = Some(place);
    }
}

pub(super) fn unique_picker(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    active_list: Option<LegacyList>,
    desired: Option<u32>,
    index: Option<&CardSignatureIndex>,
) -> LegacyFilterModalObservation {
    let cells = portraits(UNIQUE, frame, mapper, boxes, index);
    let mut targets = cells.iter().filter(|p| desired.is_some() && p.id == desired);
    let mut selected = cells.iter().filter(|p| p.selected);
    LegacyFilterModalObservation {
        active_list,
        active_tab: Some(LegacyFilterTab::Filter),
        visible_section: Some(LegacyFilterSection::MiddleUnique),
        unique_picker_open: true,
        unique_target_button: targets
            .next()
            .map(|p| p.center)
            .filter(|_| targets.next().is_none()),
        unique_selected_trainee_id: selected
            .next()
            .and_then(|p| p.id)
            .filter(|_| selected.next().is_none()),
        unique_picker_confirm_button: crate::vision_prep::summary_button(
            frame,
            mapper,
            boxes,
            &["确定", "决定"],
        ),
        ..Default::default()
    }
}

pub(super) fn unique_summary(
    frame: &Frame,
    mapper: &ViewportMapper,
    index: Option<&CardSignatureIndex>,
) -> Option<u32> {
    let region = AnchoredRegion {
        corners: [0.625, 0.337, 0.725, 0.393],
        zone: AnchorZone::Scale,
    };
    match_portrait(frame, mapper, region, index?).map(|(id, _)| id)
}
