//! Pure-vision detector and structured option reader for Skill Evolution (`技能进化`).

use uma_core::{AnchorZone, Frame, StageRect, ViewportMapper};

use crate::color_probe::{HsvRange, hsv, samples};
use crate::region::Crop;
use crate::skill_scrollbar::{ScrollbarState, probe_skill_scrollbar};
use crate::{AnchoredRegion, OcrTextBox, is_green_button, is_white_button};

const HSV_SAMPLES: f32 = 512.0;
mod cn;
pub use cn::{EvolutionOptOut, reveal_palette};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillEvolutionHit {
    Confirm((i32, i32)),
    SelectOption((i32, i32)),
    Skip((i32, i32)),
}

impl SkillEvolutionHit {
    pub fn tap(self) -> (i32, i32) {
        match self {
            Self::Confirm(p) | Self::SelectOption(p) | Self::Skip(p) => p,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservedEvolutionOption {
    pub label: String,
    pub checked: bool,
    pub target: (i32, i32),
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ObservedSkillEvolution {
    /// One result in the CN sequence. Only the final card carries a click prompt.
    pub is_reveal: bool,
    pub is_confirm_modal: bool,
    /// The confirmation lists gold skills and every one of them stays as it is.
    pub keeps_all: bool,
    /// Explicit abandonment prompt with distinct Cancel and Confirm buttons.
    pub is_skip_confirm_modal: bool,
    /// The scenario's evolutions, offered after the choice on the first page.
    pub is_scenario_page: bool,
    /// True only when an explicit post-evolution completion modal (e.g. `进化完成`)
    /// is positively observed alongside a single close/confirm button.
    pub is_complete_modal: bool,
    /// Ordered modal lines for catalog resolution, preserving duplicates and unreadable items.
    pub modal_skill_labels: Vec<String>,
    /// Only rows with positive checkbox evidence are selectable.
    pub options: Vec<ObservedEvolutionOption>,
    pub opt_outs: Vec<EvolutionOptOut>,
    /// Whether any evolution on the page is chosen, with or without a title that was read.
    /// None while the radio button of one of them is unclear.
    pub evolution_ticked: Option<bool>,
    pub disabled_labels: Vec<String>,
    /// How many more the scenario page takes: "还可选择 2 个".
    pub scenario_left: Option<u8>,
    pub has_unreadable_row: bool,
    pub scrollbar: ScrollbarState,
    pub list_rect_px: Option<StageRect>,
    pub confirm_tap: Option<(i32, i32)>,
    pub skip_tap: Option<(i32, i32)>,
}

impl ObservedSkillEvolution {
    /// The header is checked by `observe_skill_evolution`. A visible list can identify
    /// the scene even when there is no selectable option or enabled action.
    pub fn is_evolution_screen(&self) -> bool {
        self.is_confirm_modal
            || self.is_skip_confirm_modal
            || self.is_complete_modal
            || self.confirm_tap.is_some()
            || self.skip_tap.is_some()
            || !self.options.is_empty()
            || self.has_unreadable_row
            || !self.disabled_labels.is_empty()
            || matches!(self.scrollbar, ScrollbarState::Bar { .. })
    }

    /// Evidence for the current viewport only. Coverage of earlier pages belongs to the caller.
    pub fn verified_list_end(&self) -> bool {
        !self.has_unreadable_row
            && (!self.options.is_empty() || !self.disabled_labels.is_empty())
            && matches!(
                self.scrollbar,
                ScrollbarState::NoBar | ScrollbarState::Bar { at_bottom: true, .. }
            )
    }
}

fn is_complete_marker(t: &str) -> bool {
    [
        "进化完成",
        "进化成功",
        "已完成进化",
        "进化技能获得",
        "获得进化技能",
        "技能已进化",
        "已成功进化",
    ]
    .iter()
    .any(|marker| t.contains(marker))
}

fn is_skip_prompt(t: &str) -> bool {
    [
        "跳过技能进化",
        "跳过进化",
        "放弃技能进化",
        "放弃进化",
        "不进行技能进化",
        "不进化技能",
        "不进行进化",
        "不进化并",
        "是否不进化",
        "不进化吗",
        "不进化就",
    ]
    .iter()
    .any(|marker| t.contains(marker))
}

fn collect_modal_labels(boxes: &[OcrTextBox], body: StageRect) -> Vec<String> {
    let mut hits: Vec<_> = boxes.iter().filter(|b| b.centered_in(body)).collect();
    hits.sort_by_key(|b| (b.rect_px.y, b.rect_px.x));
    // OCR can emit separate boxes for the base, arrow and result with slightly
    // different baselines. Retain horizontal order without joining adjacent cards.
    let mut labels = Vec::new();
    let mut lines = hits.as_mut_slice();
    while let Some(first) = lines.first() {
        let baseline = center_y(first);
        let end = lines.partition_point(|b| b.rect_px.y <= baseline);
        let (row, rest) = lines.split_at_mut(end);
        lines = rest;
        row.sort_by_key(|b| b.rect_px.x);
        for b in row {
            let text = b.confident_text(0.80).unwrap_or_default();
            if !matches!(
                text,
                "确定" | "决定" | "进化" | "完成" | "取消" | "跳过" | "不进化" | "关闭" | "OK" | "确认"
            ) {
                labels.push(text.to_owned());
            }
        }
    }
    labels
}

fn rect_center(r: StageRect) -> (i32, i32) {
    (
        r.x.saturating_add(r.width / 2) as i32,
        r.y.saturating_add(r.height / 2) as i32,
    )
}

fn crop_cov(frame: &Frame, rect: StageRect, range: HsvRange) -> f32 {
    let Some(crop) = Crop::new(frame, rect) else {
        return 0.0;
    };
    samples(&crop).filter(|&rgb| range.contains(hsv(rgb))).count() as f32 / HSV_SAMPLES
}

fn unique_button(
    frame: &Frame,
    region: StageRect,
    boxes: &[OcrTextBox],
    labels: &[&str],
    pred: fn(&Frame, StageRect) -> bool,
) -> Option<(i32, i32)> {
    let mut hits = boxes.iter().filter(|b| {
        b.centered_in(region)
            && b.confident_text(0.85).is_some_and(|t| labels.contains(&t))
            && pred(frame, b.rect_px)
    });
    let hit = hits.next()?;
    hits.next().is_none().then(|| rect_center(hit.rect_px))
}

/// Observes the Skill Evolution (`技能进化`) screen or confirmation modal with structured options.
pub fn observe_skill_evolution(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) -> Option<ObservedSkillEvolution> {
    if let Some(result) = cn::reveal(frame, mapper, boxes).or_else(|| cn::scenario_prompt(frame, mapper, boxes)) {
        return Some(result);
    }
    let region = |zone, corners| AnchoredRegion { zone, corners }.pixels(mapper);
    let hdr_top = region(AnchorZone::Top, [0.05, 0.0, 0.95, 0.12])?;
    let hdr_modal = region(AnchorZone::Scale, [0.15, 0.12, 0.85, 0.44])?;
    let heading = crate::ocr::line_label(region(AnchorZone::Scale, [0.24, 0.024, 0.76, 0.075])?, boxes, 0.90);
    // The evolution of a skill bought in the career is headed 觉醒技能进化选择.
    let heading = heading.as_deref().map(|h| h.strip_prefix("觉醒").unwrap_or(h));
    if heading == Some("技能进化确认") {
        return cn::confirmation(frame, mapper, boxes);
    }
    let in_top = boxes.iter().any(|b| {
        b.centered_in(hdr_top)
            && b.confident_text(0.85)
                .is_some_and(|t| t.contains("技能进化") || is_complete_marker(t))
    });
    // A modal can leave the page title visible behind it.
    let header = boxes
        .iter()
        .filter(|b| {
            b.centered_in(hdr_modal)
                && b.confident_text(0.85).is_some_and(|t| {
                    matches!(t, "技能进化" | "技能进化确认")
                        || is_complete_marker(t)
                        || is_skip_prompt(t)
                        || (!in_top && t.contains("技能进化"))
                })
        })
        .min_by_key(|b| b.rect_px.y);
    if let Some(header) = header {
        return observe_modal(frame, mapper, boxes, header);
    }
    if !in_top {
        return None;
    }

    let bot_right = region(AnchorZone::Bottom, [0.45, 0.85, 0.96, 0.99])?;
    let bot_left = region(AnchorZone::Bottom, [0.04, 0.85, 0.55, 0.99])?;
    let confirm_tap = unique_button(frame, bot_right, boxes, &["确定", "决定", "进化", "完成"], is_green_button);
    let skip_tap = unique_button(frame, bot_left, boxes, &["取消", "跳过", "不进化"], is_white_button);

    match heading {
        Some("剧本技能进化选择") => return Some(cn::scenario_page(frame, mapper, boxes, confirm_tap)),
        Some("技能进化选择") => return cn::picker(frame, mapper, boxes, confirm_tap),
        _ => {}
    }

    let list = AnchoredRegion {
        corners: [0.16, 0.22, 0.78, 0.82],
        zone: AnchorZone::Scale,
    };
    let list_r = list.pixels(mapper)?;
    let track = AnchoredRegion {
        corners: [0.955, list.corners[1], 0.985, list.corners[3]],
        zone: AnchorZone::Scale,
    };
    let mut observed = ObservedSkillEvolution {
        scrollbar: probe_skill_scrollbar(frame, mapper, Some(track)).effective_state(),
        list_rect_px: Some(list_r),
        confirm_tap,
        skip_tap,
        ..Default::default()
    };
    let full_scale = region(AnchorZone::Scale, [0.0, 0.0, 1.0, 1.0])?;
    let gutter = StageRect {
        x: full_scale.x + full_scale.width * 6 / 100,
        width: (full_scale.width * 7 / 100).max(1),
        ..list_r
    };
    let half = (full_scale.height * 25 / 1000).max(1);
    let mut anchors = checkbox_rows(frame, gutter, half)?;
    let mut items: Vec<_> = boxes.iter().filter(|b| b.centered_in(list_r)).collect();
    items.sort_by_key(|b| (b.rect_px.y, b.rect_px.x));
    // A disabled card may have a lock instead of a checkbox.
    for b in &items {
        if matches!(b.confident_text(0.80), Some("条件不足" | "锁定")) {
            let y = center_y(b);
            if !anchors.iter().any(|cy| cy.abs_diff(y) <= half * 2) {
                anchors.push(y);
            }
        }
    }
    anchors.sort_unstable();
    for cy in anchors {
        let (label, disabled) = match row_title(&items, cy, half) {
            Some(title) if cy >= list_r.y + half && cy + half <= list_r.y + list_r.height => title,
            _ => {
                observed.has_unreadable_row = true;
                continue;
            }
        };
        if disabled {
            observed.disabled_labels.push(label);
            continue;
        }
        let checkbox = StageRect {
            y: cy - half,
            height: 2 * half,
            ..gutter
        };
        let green = crop_cov(frame, checkbox, GREEN_CB);
        let checked = green >= 0.20;
        if checked || (green < 0.08 && crop_cov(frame, checkbox, WHITE_CB) >= 0.28) {
            observed.options.push(ObservedEvolutionOption {
                label,
                checked,
                target: rect_center(checkbox),
            });
        } else {
            observed.has_unreadable_row = true;
        }
    }
    Some(observed)
}

fn observe_modal(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    header: &OcrTextBox,
) -> Option<ObservedSkillEvolution> {
    let region = |corners| {
        AnchoredRegion {
            zone: AnchorZone::Scale,
            corners,
        }
        .pixels(mapper)
    };
    let modal_ok = region([0.45, 0.58, 0.96, 0.87])?;
    let modal_cancel = region([0.04, 0.58, 0.55, 0.87])?;
    let modal_close = region([0.04, 0.58, 0.96, 0.87])?;
    let region = region([0.08, 0.12, 0.92, 0.87])?;
    let has = |marker: fn(&str) -> bool| {
        boxes
            .iter()
            .any(|b| b.centered_in(region) && b.confident_text(0.85).is_some_and(marker))
    };
    let labels = |(_, y): (i32, i32)| {
        let top = header.rect_px.y + header.rect_px.height;
        collect_modal_labels(
            boxes,
            StageRect {
                y: top,
                height: (y as u32).saturating_sub(top),
                ..region
            },
        )
    };
    let skip_tap = unique_button(
        frame,
        modal_cancel,
        boxes,
        &["取消", "跳过", "不进化"],
        is_white_button,
    );
    if has(is_complete_marker) {
        if skip_tap.is_some() || has(is_skip_prompt) {
            return None;
        }
        let is_modal_btn = |f: &Frame, r: StageRect| is_white_button(f, r) || is_green_button(f, r);
        let close = unique_button(
            frame,
            modal_close,
            boxes,
            &["关闭", "确定", "确认", "OK", "决定"],
            is_modal_btn,
        )?;
        return Some(ObservedSkillEvolution {
            is_complete_modal: true,
            modal_skill_labels: labels(close),
            confirm_tap: Some(close),
            ..Default::default()
        });
    }
    if has(is_skip_prompt) {
        let cancel = skip_tap?;
        let ok = unique_button(
            frame,
            modal_ok,
            boxes,
            &["确定", "确认", "跳过", "不进化"],
            is_green_button,
        )?;
        if cancel.0 >= ok.0 || has(|t| t.contains("消耗") || t.contains('→')) {
            return None;
        }
        return Some(ObservedSkillEvolution {
            is_skip_confirm_modal: true,
            confirm_tap: Some(ok),
            skip_tap,
            ..Default::default()
        });
    }
    let confirm_tap = unique_button(
        frame,
        modal_ok,
        boxes,
        &["确定", "确认", "决定", "进化", "完成"],
        is_green_button,
    );
    Some(ObservedSkillEvolution {
        is_confirm_modal: true,
        modal_skill_labels: labels(confirm_tap.or(skip_tap)?),
        confirm_tap,
        skip_tap,
        ..Default::default()
    })
}

const WHITE_CB: HsvRange = HsvRange {
    hue_deg: [0.0, 360.0],
    saturation: [0.0, 0.16],
    value: [0.82, 1.0],
};
const GREEN_CB: HsvRange = HsvRange {
    hue_deg: [65.0, 135.0],
    saturation: [0.45, 1.0],
    value: [0.65, 1.0],
};

// Only compact vertical color runs are checkbox candidates. A long white
// margin or a description line cannot manufacture another option.
fn checkbox_rows(frame: &Frame, gutter: StageRect, half: u32) -> Option<Vec<u32>> {
    let crop = Crop::new(frame, gutter)?;
    let mut rows = Vec::new();
    let mut start = 0;
    let mut previous = None;
    for y in 0..=gutter.height {
        let color = (y < gutter.height)
            .then(|| {
                let (mut green, mut white) = (0, 0);
                for i in 0..16 {
                    let pixel = hsv(crop.rgb((2 * i + 1) * gutter.width / 32, y));
                    green += u32::from(GREEN_CB.contains(pixel));
                    white += u32::from(WHITE_CB.contains(pixel));
                }
                if green >= 4 {
                    Some(true)
                } else if white >= 5 {
                    Some(false)
                } else {
                    None
                }
            })
            .flatten();
        if color != previous {
            let height = y - start;
            if previous.is_some() && (half / 2..=half * 3).contains(&height) {
                rows.push(gutter.y + start + height / 2);
            }
            previous = color;
            start = y;
        }
    }
    Some(rows)
}

fn center_y(b: &OcrTextBox) -> u32 {
    b.rect_px.y + b.rect_px.height / 2
}

fn row_title(items: &[&OcrTextBox], cy: u32, half: u32) -> Option<(String, bool)> {
    let mut disabled = false;
    let mut title = Vec::new();
    let mut baseline = None;
    for &item in items {
        let y = center_y(item);
        if y + half < cy || y > cy + 2 * half {
            continue;
        }
        match item.text.trim() {
            "条件不足" | "锁定" => {
                item.confident_text(0.80)?;
                disabled = true;
            }
            "条件达成" | "可进化" | "条件已达成" | "已达成" => {
                item.confident_text(0.80)?;
            }
            text if text.starts_with("进化条件") => {}
            _ if y.abs_diff(cy) <= half && item.rect_px.y <= *baseline.get_or_insert(y) => {
                title.push((item.rect_px.x, item.confident_text(0.80)?));
            }
            _ => {}
        }
    }
    title.sort_by_key(|(x, _)| *x);
    let text: String = title.into_iter().map(|(_, text)| text).collect();
    let result = text.rsplit('→').next()?.trim();
    (!result.is_empty()).then(|| (result.to_owned(), disabled))
}

/// Detects the Skill Evolution (`技能进化`) screen/confirm modal via top or modal banner text.
pub fn probe_skill_evolution(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) -> Option<SkillEvolutionHit> {
    let obs = observe_skill_evolution(frame, mapper, boxes)?;
    if obs.is_skip_confirm_modal {
        return obs.confirm_tap.map(SkillEvolutionHit::Skip);
    }
    if obs.is_confirm_modal || obs.is_complete_modal {
        return obs.confirm_tap.map(SkillEvolutionHit::Confirm);
    }
    if let Some(confirm) = obs.confirm_tap {
        return Some(SkillEvolutionHit::Confirm(confirm));
    }
    if let Some(opt) = obs.options.iter().find(|o| !o.checked) {
        return Some(SkillEvolutionHit::SelectOption(opt.target));
    }
    obs.skip_tap.map(SkillEvolutionHit::Skip)
}
