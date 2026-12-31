//! CN evolution picker. Only pink destination cards carry a selectable
//! evolution. Gold originals and the separate opt-out radios are not skills.
use super::*;

/// A title stands alone in the field of its card and counts only when it names an evolved
/// skill of the game data. Rare characters read weakly: 饿狼獠牙 at 0.82 to 0.86.
pub(super) const TITLE_CONFIDENCE: f32 = 0.70;

/// The list of every evolution page, and the scrollbar beside it. The cards end two thousandths
/// before the rail, and their edge is blurred on larger screens.
pub(super) const LIST: AnchoredRegion = panel([0.0, 0.082, 1.0, 0.812]);
pub(super) const RAIL: AnchoredRegion = panel([0.960, 0.088, 0.972, 0.806]);
/// Measured across the picker: the gap between long titles and the detail icon, in thousandths.
/// A stroke of the last character through a probe would cut a single card into two short rows.
const CARD: [u32; 3] = [830, 840, 850];

/// 不进化 closes the choices of one gold skill and is one of its radio buttons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvolutionOptOut {
    /// The evolution right above it, empty while its title is unread.
    pub after: String,
    pub checked: bool,
    pub target: (i32, i32),
}

const fn panel(corners: [f64; 4]) -> AnchoredRegion {
    AnchoredRegion {
        corners,
        zone: AnchorZone::Scale,
    }
}

/// The slanted result ribbon appears over a moving background. Its right
/// edge stays pink even during the bright entrance flash.
pub fn reveal_palette(frame: &Frame, mapper: &ViewportMapper) -> bool {
    let Some(crop) = panel([0.935, 0.746, 0.98, 0.79]).crop(frame, mapper) else {
        return false;
    };
    samples(&crop)
        .filter(|&[r, g, b]| r > 195. && b > g + 30. && r > g + 35.)
        .count()
        > 128
}

pub(super) fn reveal(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) -> Option<ObservedSkillEvolution> {
    let ribbon = panel([0.0, 0.62, 0.96, 0.81]).pixels(mapper)?;
    let mut rows = boxes.iter().filter(|b| b.centered_in(ribbon));
    let (a, b) = (rows.next()?, rows.next()?);
    let (heading, title) = if center_y(a) < center_y(b) { (a, b) } else { (b, a) };
    if rows.next().is_some()
        || heading.confident_text(0.90)?.trim_end_matches(['！', '!']) != "技能进化"
        || !reveal_palette(frame, mapper)
        || !heading.centered_in(panel([0.03, 0.65, 0.42, 0.719]).pixels(mapper)?)
        || !title.centered_in(panel([0.28, 0.72, 0.72, 0.793]).pixels(mapper)?)
    {
        return None;
    }
    let prompt = panel([0.38, 0.90, 0.62, 0.98]).pixels(mapper)?;
    let confirm_tap = (crate::ocr::single_label(prompt, boxes, 0.90) == Some("点击")).then(|| rect_center(prompt));
    Some(ObservedSkillEvolution {
        is_complete_modal: true,
        is_reveal: true,
        confirm_tap,
        modal_skill_labels: vec![title.confident_text(TITLE_CONFIDENCE)?.to_owned()],
        ..Default::default()
    })
}

/// The page is optional: its 确定 is green although no box is ticked. 返回 leads to the first page.
/// A pair whose gold skill has evolved already is grey and offers nothing.
pub(super) fn scenario_page(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    confirm_tap: Option<(i32, i32)>,
) -> ObservedSkillEvolution {
    let back = panel([0.06, 0.89, 0.49, 0.96]).pixels(mapper)
        .and_then(|region| unique_button(frame, region, boxes, &["返回"], is_white_button));
    let mut obs = ObservedSkillEvolution {
        is_scenario_page: true,
        confirm_tap,
        skip_tap: back,
        scenario_left: panel([0.02, 0.81, 0.79, 0.855]).pixels(mapper).and_then(|bar| scenario_left(bar, boxes)),
        ..Default::default()
    };
    if let Some(list) = LIST.pixels(mapper) {
        for (y0, y1) in destination_rows(frame, list).unwrap_or_default() {
            match scenario_row(frame, list, boxes, y0, y1 - y0) {
                Some(option) => obs.options.push(option),
                None => obs.has_unreadable_row = true,
            }
        }
    }
    obs
}

fn scenario_left(bar: StageRect, boxes: &[OcrTextBox]) -> Option<u8> {
    boxes.iter().filter(|b| b.centered_in(bar)).find_map(|b| {
        let text: String = b.confident_text(0.80)?.split_whitespace().collect();
        if text == "无法选择更多" {
            return Some(0);
        }
        text.strip_prefix("还可选择")?.strip_suffix('个')?.parse().ok()
    })
}

/// The box to tick stands between the gold card and the pink one that starts at `top`.
fn scenario_row(frame: &Frame, list: StageRect, boxes: &[OcrTextBox], top: u32, height: u32) -> Option<ObservedEvolutionOption> {
    if !(list.height * 16 / 100..=list.height * 19 / 100).contains(&height) {
        return None;
    }
    let title = StageRect {
        x: list.x + list.width * 30 / 100,
        y: list.y + top,
        width: list.width * 57 / 100,
        height: height / 4,
    };
    let label = crate::ocr::line_label(title, boxes, TITLE_CONFIDENCE)?;
    let half = list.width * 35 / 1000;
    let tick = StageRect {
        x: list.x + list.width * 87 / 1000 - half,
        y: (list.y + top).checked_sub(height / 8 + half)?,
        width: half * 2,
        height: half * 2,
    };
    let green = crop_cov(frame, tick, GREEN_CB);
    let checked = green >= 0.20;
    (checked || green < 0.08 && crop_cov(frame, tick, WHITE_CB) >= 0.28)
        .then(|| ObservedEvolutionOption { label, checked, target: rect_center(tick) })
}

/// Asks once more when the page above is left without a tick. It names no skill and no price.
pub(super) fn scenario_prompt(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) -> Option<ObservedSkillEvolution> {
    let has = |region, words: &str| boxes.iter()
        .any(|b| b.centered_in(region) && b.confident_text(0.90).is_some_and(|t| t.starts_with(words)));
    if !has(panel([0.24, 0.29, 0.76, 0.36]).pixels(mapper)?, "剧本技能进化确认")
        || !has(panel([0.10, 0.40, 0.90, 0.48]).pixels(mapper)?, "尚未选择进化剧本技能")
    {
        return None;
    }
    let button = |x: [f64; 2], label, colour: fn(&Frame, StageRect) -> bool| {
        unique_button(frame, panel([x[0], 0.62, x[1], 0.69]).pixels(mapper)?, boxes, &[label], colour)
    };
    Some(ObservedSkillEvolution {
        is_scenario_page: true,
        confirm_tap: button([0.51, 0.94], "确定", is_green_button),
        skip_tap: button([0.06, 0.49], "取消", is_white_button),
        ..Default::default()
    })
}

pub(super) fn confirmation(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) -> Option<ObservedSkillEvolution> {
    // The caller has read the heading. The two sentences only repeat it.
    let list = LIST.pixels(mapper)?;
    // Two skills and the scenario section below them do not fit. The trainee's own skills
    // end at its heading. Below it only cards that are whole can be read.
    let end = match probe_skill_scrollbar(frame, mapper, Some(RAIL)).effective_state() {
        ScrollbarState::NoBar => list.height,
        ScrollbarState::Bar { at_top: true, .. } => {
            let heading = boxes.iter().find(|b| {
                b.centered_in(list) && b.confident_text(0.85).is_some_and(|t| t.starts_with("剧本技能进化"))
            })?;
            heading.rect_px.y.checked_sub(list.y)?
        }
        _ => return None,
    };
    let ok = unique_button(
        frame,
        panel([0.51, 0.89, 0.94, 0.96]).pixels(mapper)?,
        boxes,
        &["确定"],
        is_green_button,
    )?;
    let cancel = unique_button(
        frame,
        panel([0.06, 0.89, 0.49, 0.96]).pixels(mapper)?,
        boxes,
        &["取消"],
        is_white_button,
    )?;
    let mut labels = Vec::new();
    for (y0, y1) in destination_rows(frame, list)? {
        let h = y1 - y0;
        if !(list.height * 16 / 100..=list.height * 19 / 100).contains(&h) {
            if y0 >= end {
                break;
            }
            return None;
        }
        let title = StageRect {
            x: list.x + list.width / 5,
            y: list.y + y0,
            width: list.width * 7 / 10,
            height: h / 4,
        };
        labels.push(crate::ocr::line_label(title, boxes, TITLE_CONFIDENCE)?);
    }
    // A gold skill that stays has a white field in place of the pink card.
    let keeps_all = labels.is_empty();
    if keeps_all {
        // Without a skill of the trainee the scenario section is the first one.
        let end = if end < list.height / 20 { list.height } else { end };
        let mut fields = white_rows(frame, list)?.into_iter().filter(|&(y0, _)| y0 < end).peekable();
        fields.peek()?;
        if !fields.all(|field| says_no_evolution(boxes, list, field)) {
            return None;
        }
    }
    Some(ObservedSkillEvolution {
        is_confirm_modal: true,
        keeps_all,
        modal_skill_labels: labels,
        confirm_tap: Some(ok),
        skip_tap: Some(cancel),
        ..Default::default()
    })
}

fn destination_rows(frame: &Frame, list: StageRect) -> Option<Vec<(u32, u32)>> {
    rows_of(frame, list, CARD, |[r, g, b]| r > 225. && g < 221. && b > g + 12. && r > g + 25.)
}

/// The white fields. The page around them is grey.
fn white_rows(frame: &Frame, list: StageRect) -> Option<Vec<(u32, u32)>> {
    rows_of(frame, list, CARD, |rgb| rgb.iter().all(|&c| c >= 250.))
}

fn says_no_evolution(boxes: &[OcrTextBox], list: StageRect, (top, bottom): (u32, u32)) -> bool {
    let field = StageRect { y: list.y + top, height: bottom - top, ..list };
    boxes.iter().any(|b| b.centered_in(field) && b.confident_text(0.85).is_some_and(|t| t.starts_with("不进化")))
}

/// Where all three places across the list have the colour.
pub(super) fn rows_of(
    frame: &Frame, list: StageRect, across: [u32; 3], colour: impl Fn([f32; 3]) -> bool,
) -> Option<Vec<(u32, u32)>> {
    let crop = Crop::new(frame, list)?;
    let mut rows = Vec::new();
    let mut start = None;
    for y in 0..=list.height {
        let inside = y < list.height
            && across.iter().all(|x| colour(crop.rgb(list.width * x / 1000, y)));
        if inside {
            start.get_or_insert(y);
        } else if let Some(y0) = start.take()
            && y - y0 > list.height / 50
        {
            rows.push((y0, y));
        }
    }
    Some(rows)
}

/// Whether the radio button beside a field is ticked, and its place.
fn radio(frame: &Frame, list: StageRect, middle: u32) -> Option<(bool, (i32, i32))> {
    let radius = list.width / 64;
    let button = StageRect {
        x: list.x + list.width * 89 / 1000 - radius,
        y: list.y + middle.checked_sub(radius)?,
        width: radius * 2,
        height: radius * 2,
    };
    let checked = crop_cov(frame, button, GREEN_CB) >= 0.85;
    (checked || crop_cov(frame, button, WHITE_CB) >= 0.85).then(|| (checked, rect_center(button)))
}

pub(super) fn picker(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    confirm_tap: Option<(i32, i32)>,
) -> Option<ObservedSkillEvolution> {
    let list = LIST.pixels(mapper)?;
    let bar = probe_skill_scrollbar(frame, mapper, Some(RAIL));
    let mut obs = ObservedSkillEvolution {
        scrollbar: bar.effective_state(),
        list_rect_px: Some(list),
        // 取消 leaves without an answer, and the page comes back.
        confirm_tap,
        ..Default::default()
    };
    let fields = white_rows(frame, list)?;
    let mut ticks = Vec::new();
    for (y0, y1) in destination_rows(frame, list)? {
        if (y0 == 0 && !bar.at_top) || (y1 == list.height && !bar.at_bottom) {
            ticks.push(None);
            continue;
        }
        let h = y1 - y0;
        if !(list.height * 16 / 100..=list.height * 19 / 100).contains(&h) {
            obs.has_unreadable_row = true;
            ticks.push(None);
            continue;
        }
        let title = StageRect {
            x: list.x + list.width * 30 / 100,
            y: list.y + y0,
            width: list.width * 57 / 100,
            height: h / 4,
        };
        let label = crate::ocr::line_label(title, boxes, TITLE_CONFIDENCE);
        let ticked = radio(frame, list, y0 + h / 2);
        ticks.push(ticked.map(|(checked, _)| checked));
        let Some((checked, target)) = ticked else {
            obs.has_unreadable_row = true;
            continue;
        };
        let below = fields.iter().find(|&&(top, bottom)| {
            (y1..y1 + list.height * 3 / 100).contains(&top)
                && (list.height * 7 / 100..=list.height * 10 / 100).contains(&(bottom - top))
        });
        if let Some(&(top, bottom)) = below
            && says_no_evolution(boxes, list, (top, bottom))
            && let Some((checked, target)) = radio(frame, list, (top + bottom) / 2)
        {
            obs.opt_outs.push(EvolutionOptOut { after: label.clone().unwrap_or_default(), checked, target });
        }
        match label {
            Some(label) => obs.options.push(ObservedEvolutionOption { label, checked, target }),
            None => obs.has_unreadable_row = true,
        }
    }
    obs.evolution_ticked = if ticks.contains(&Some(true)) { Some(true) }
        else { (!ticks.is_empty() && !ticks.contains(&None)).then_some(false) };
    Some(obs)
}
