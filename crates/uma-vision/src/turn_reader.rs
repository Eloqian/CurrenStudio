mod calendar;
mod countdown;
mod energy;
mod mood;
mod status;
pub(crate) use energy::energy_strip;
pub use calendar::parse_cn_calendar;
pub use countdown::parse_countdown;
use status::{parse_stat_cap, printed_value, whole_value, without_cut_values};

use crate::{
    AnchoredRegion, ColorMarker, HsvRange, OcrEngine, OcrError, OcrTextBox,
    color_probe::hsv,
    ocr::single_label,
};
use serde::{Deserialize, Serialize};
use std::str::FromStr;
use uma_core::{Frame, ViewportMapper};

#[derive(Debug, Default, PartialEq, Clone)]
pub struct VisionTurnObservation {
    pub vital_pct: Option<f32>,
    /// Capacity inferred from an observed right cap and the configured 100-point span.
    pub observed_max_vital: Option<u16>,
    pub mood: Option<u8>,
    pub turn: Option<u16>,
    pub skill_pt: Option<u32>,
    pub five_status: [Option<u16>; 5],
    pub five_status_caps: [Option<u16>; 5],
    pub training_failure_pct: [Option<u8>; 5],
    /// The countdown says that today is a race day.
    pub race_day: bool,
}

/// Regions are supplied for the observed scene. A hidden or unconfigured field has no region.
#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TurnLayout {
    pub vital_pct: Option<AnchoredRegion>,
    pub mood: Option<AnchoredRegion>,
    pub turn: Option<AnchoredRegion>,
    pub turn_variants: Vec<AnchoredRegion>,
    /// The second word of the date before the debut. The gap in front of it can spoil the whole line.
    pub turn_debut: Option<AnchoredRegion>,
    pub turn_countdown: Option<AnchoredRegion>,
    /// The goal line names the stage of the finals. The date line does not.
    pub finals_goal: Option<AnchoredRegion>,
    pub skill_pt: Option<AnchoredRegion>,
    pub skill_pt_variants: Vec<AnchoredRegion>,
    pub five_status: [Option<AnchoredRegion>; 5],
    pub five_status_variants: [Option<AnchoredRegion>; 5],
    pub five_status_caps: [Option<AnchoredRegion>; 5],
    pub training_failure_pct: [Option<AnchoredRegion>; 5],
}

fn integer<T: FromStr>(s: &str) -> Option<T> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn parse_skill_pt(text: &str) -> Option<u32> {
    let s = text.trim();
    integer(s.strip_prefix("技能点数").or_else(|| s.strip_prefix("技能點數")).unwrap_or(s).trim())
        .filter(|&v| v <= 20_000)
}

fn percent(s: &str) -> &str {
    s.strip_suffix(['%', '％']).unwrap_or(s)
}

/// Interior of a horizontal energy bar, excluding its border and overlaid labels.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnergyBar {
    pub region: AnchoredRegion,
    pub filled: HsvRange,
    pub track: HsvRange,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MoodIndicator {
    pub region: AnchoredRegion,
    /// Signatures in order from mood 1 (lowest) through 5.
    pub colors: [HsvRange; 5],
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TrainingLayout {
    pub stat_gains: [Option<AnchoredRegion>; 5],
    pub skill_pt_gain: Option<AnchoredRegion>,
    pub friend_badges: Vec<ColorMarker>,
    pub rainbow_badges: Vec<ColorMarker>,
}

#[derive(Debug, Default, PartialEq)]
pub struct TrainingProjection {
    pub stat_gains: [Option<u16>; 5],
    pub skill_pt_gain: Option<u16>,
    pub friend_count: Option<usize>,
    pub rainbow_count: Option<usize>,
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HudLayout {
    pub numbers: TurnLayout,
    pub energy_bar: Option<EnergyBar>,
    pub mood_indicator: Option<MoodIndicator>,
    /// On the training page only the end of the preview bar positions the badge.
    #[serde(skip)]
    pub mood_preview: Option<crate::EnergyPreviewBar>,
    /// Configure only the projections visible in this scene, in five-stat order.
    pub training: [TrainingLayout; 5],
}

#[derive(Debug, Default, PartialEq)]
pub struct HudObservation {
    pub turn: VisionTurnObservation,
    pub training: [TrainingProjection; 5],
}

/// Crop around ink matching `is_ink`, clamped strictly inside `region` so nearby headers/badges never bleed in.
pub(crate) fn tight_ink_rect(
    frame: &Frame,
    mapper: &ViewportMapper,
    region: AnchoredRegion,
    pad_x_frac: f32,
    pad_y_frac: f32,
    is_ink: impl Fn(crate::HsvColor) -> bool,
) -> Option<uma_core::StageRect> {
    let crop = region.crop(frame, mapper)?;
    let crect = crop.rect();
    let (mut count, mut min_x, mut min_y, mut max_x, mut max_y) =
        (0u32, crect.width, crect.height, 0u32, 0u32);
    for y in 0..crect.height {
        for x in 0..crect.width {
            if is_ink(hsv(crop.rgb(x, y))) {
                count += 1;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    let area = crect.width.saturating_mul(crect.height);
    if count > 0 && count.saturating_mul(200) >= area {
        let ih = (max_y - min_y + 1).max(1) as f32;
        let pad_x = (ih * pad_x_frac).round() as u32;
        let pad_y = (ih * pad_y_frac).round() as u32;
        let x0 = crect.x + min_x.saturating_sub(pad_x);
        let y0 = crect.y + min_y.saturating_sub(pad_y);
        let x1 = (crect.x + max_x + 1 + pad_x).min(crect.x + crect.width);
        let y1 = (crect.y + max_y + 1 + pad_y).min(crect.y + crect.height);
        return Some(uma_core::StageRect {
            x: x0,
            y: y0,
            width: x1.saturating_sub(x0).max(1),
            height: y1.saturating_sub(y0).max(1),
        });
    }
    Some(crect)
}

impl HudLayout {
    /// Recognize configured numeric crops once each. Color-only observation needs no OCR runtime.
    pub fn observe_frame(
        &self,
        frame: &Frame,
        mapper: &ViewportMapper,
        ocr: Option<&OcrEngine>,
        min_confidence: f32,
    ) -> Result<HudObservation, OcrError> {
        let mut lines = Vec::new();
        if let Some(ocr) = ocr {
            let n = &self.numbers;
            let regions = [n.turn, n.turn_countdown, n.finals_goal, n.skill_pt, n.mood, n.vital_pct]
                .into_iter()
                .chain(n.turn_variants.iter().copied().map(Some))
                .chain(n.skill_pt_variants.iter().copied().map(Some))
                .chain(n.five_status)
                .chain(n.five_status_variants)
                .chain(n.five_status_caps)
                .chain(n.training_failure_pct)
                .chain(
                    self.training
                        .iter()
                        .flat_map(|t| t.stat_gains.into_iter().chain([t.skill_pt_gain])),
                );
            for region in regions.flatten() {
                let Some(crop) = region.crop(frame, mapper) else {
                    continue;
                };
                let rect = crop.rect();
                if !lines.iter().any(|(r, _)| *r == rect) {
                    lines.push((rect, ocr.recognize_roi(frame, rect)?));
                }
            }
        }
        let text = |region: Option<AnchoredRegion>| {
            let rect = region?.pixels(mapper)?;
            lines
                .iter()
                .find(|(r, _)| *r == rect)?
                .1
                .as_ref()?
                .confident_text(min_confidence)
        };
        let finals = text(self.numbers.finals_goal).and_then(calendar::finals_race_turn);
        Ok(self.read(frame, mapper, finals, false, text))
    }

    /// Reuse OCR boxes from the same frame if detection has already run.
    pub fn observe_boxes(
        &self,
        frame: &Frame,
        mapper: &ViewportMapper,
        boxes: &[OcrTextBox],
        min_confidence: f32,
    ) -> HudObservation {
        self.observe_boxes_with_ocr(frame, mapper, boxes, None, min_confidence, false)
    }

    /// Reuse OCR boxes, using tight-ink ROI recognition on HUD fields when full-frame boxes miss, dip, or merge prefixes.
    /// `race_buttons`: both buttons of a compulsory race day were found on this frame.
    pub fn observe_boxes_with_ocr(
        &self,
        frame: &Frame,
        mapper: &ViewportMapper,
        boxes: &[OcrTextBox],
        ocr: Option<&OcrEngine>,
        min_confidence: f32,
        race_buttons: bool,
    ) -> HudObservation {
        let boxes = &without_cut_values(&self.numbers, frame, mapper, boxes)[..];
        let mut fallbacks: Vec<(uma_core::StageRect, OcrTextBox)> = Vec::new();
        let is_dark = |c: crate::HsvColor| c.v <= 0.65;
        if let Some(engine) = ocr {
            type InkSpec<'a> = (f32, f32, &'a dyn Fn(crate::HsvColor) -> bool);
            let try_fallback = |fallbacks: &mut Vec<(uma_core::StageRect, OcrTextBox)>,
                                region: Option<AnchoredRegion>,
                                tight: Option<InkSpec<'_>>,
                                valid: &dyn Fn(&str) -> bool| {
                let Some(reg) = region else { return false };
                let Some(rect) = reg.pixels(mapper) else { return false };
                if single_label(rect, boxes, min_confidence).is_some_and(valid) {
                    return true;
                }
                let roi = match tight {
                    Some((px, py, pred)) => {
                        tight_ink_rect(frame, mapper, reg, px, py, pred).unwrap_or(rect)
                    }
                    None => rect,
                };
                if let Ok(Some(hit)) = engine.recognize_roi(frame, roi)
                    && hit.confident_text(min_confidence).is_some_and(valid)
                {
                    fallbacks.push((rect, hit));
                    return true;
                }
                false
            };
            let is_red = |c: crate::HsvColor| {
                (c.h_deg <= 38.0 || c.h_deg >= 330.0) && c.s >= 0.40 && c.v >= 0.35
            };
            let is_countdown_ink = |c: crate::HsvColor| {
                is_red(c) || ((190.0..=245.0).contains(&c.h_deg) && c.s >= 0.35 && c.v >= 0.30)
            };
            let n = &self.numbers;
            let mut dated = false;
            let turn_standalone = n.turn.iter().chain(&n.turn_variants).any(|&region| {
                try_fallback(&mut fallbacks, Some(region), None, &|_| true);
                region.pixels(mapper).and_then(|rect| {
                    fallbacks.iter()
                        .find(|(r, _)| *r == rect)
                        .and_then(|(_, h)| h.confident_text(min_confidence))
                        .or_else(|| single_label(rect, boxes, min_confidence))
                }).is_some_and(|t| {
                    dated |= parse_cn_calendar(t, Some("1")).is_some();
                    parse_cn_calendar(t, None).is_some()
                })
            });
            if !dated {
                try_fallback(&mut fallbacks, n.turn_debut, None, &calendar::is_debut_word);
            }
            let valid_cd = |s: &str| parse_countdown(s).is_some() || s.contains("比赛日") || s.contains("比賽日");
            if !turn_standalone {
                // An isolated digit needs a glyph-sized crop, not a padded text line.
                try_fallback(&mut fallbacks, n.turn_countdown, Some((0.12, 0.12, &is_countdown_ink)), &valid_cd);
            }
            let dark: InkSpec<'_> = (0.35, 0.28, &is_dark);
            let status: InkSpec<'_> = (0.35, 0.28, &status::status_ink);
            for (primary, variant) in n.five_status.into_iter().zip(n.five_status_variants) {
                // The page pass can lose the first digit beside the rank: 1292 as 292.
                let valid = |region: Option<AnchoredRegion>| {
                    move |s: &str| region.and_then(|r| printed_value(frame, mapper, r, s)).is_some()
                };
                if !try_fallback(&mut fallbacks, primary, Some(status), &valid(primary)) {
                    try_fallback(&mut fallbacks, variant, Some(status), &valid(variant));
                }
            }
            // The full-page pass can read the column divider as a trailing 1.
            for cap in n.five_status_caps {
                try_fallback(&mut fallbacks, cap, None, &|s| parse_stat_cap(s).is_some());
            }
            for &region in n.skill_pt.iter().chain(&n.skill_pt_variants) {
                if try_fallback(&mut fallbacks, Some(region), Some(dark), &|s| parse_skill_pt(s).is_some()) {
                    break;
                }
            }
            if !turn_standalone
                && let Some(reg) = self.numbers.turn_countdown
                && let Some(rect) = reg.pixels(mapper)
                && single_label(rect, boxes, min_confidence).is_none_or(|s| !valid_cd(s))
                && !fallbacks.iter().any(|(r, h)| *r == rect && h.confident_text(min_confidence).is_some_and(valid_cd))
            {
                let wide = AnchoredRegion {
                    corners: [reg.corners[0], reg.corners[1], reg.corners[2].max(0.185), reg.corners[3]],
                    zone: reg.zone,
                };
                if let Some(wrect) = wide.pixels(mapper) {
                    let roi = tight_ink_rect(frame, mapper, wide, 0.25, 0.12, is_red).unwrap_or(wrect);
                    if let Ok(Some(hit)) = engine.recognize_roi(frame, roi)
                        && hit.confident_text(min_confidence).is_some_and(|s| s.contains("比赛日") || s.contains("比賽日"))
                    {
                        fallbacks.retain(|(r, _)| *r != rect);
                        fallbacks.push((rect, hit));
                    }
                }
            }
        }
        let text = |region: Option<AnchoredRegion>| {
            let rect = region?.pixels(mapper)?;
            if let Some((_, hit)) = fallbacks.iter().find(|(r, _)| *r == rect) {
                return hit.confident_text(min_confidence);
            }
            single_label(rect, boxes, min_confidence)
        };
        // Any other date leaves the goal line unused.
        let finals_reader = ocr.filter(|_| {
            let n = &self.numbers;
            n.turn.iter().chain(&n.turn_variants).any(|&r| text(Some(r)).is_some_and(|date| date.contains("总决赛")))
        });
        let finals = self.numbers.finals_race(mapper, boxes, min_confidence, |goal| {
            let engine = finals_reader?;
            let line = tight_ink_rect(frame, mapper, goal, 0.35, 0.28, is_dark)?;
            engine.recognize_roi(frame, line).ok().flatten()
        });
        self.read(frame, mapper, finals, race_buttons, text)
    }

    fn read<'a>(
        &self,
        frame: &Frame,
        mapper: &ViewportMapper,
        finals: Option<u16>,
        race_buttons: bool,
        text: impl Fn(Option<AnchoredRegion>) -> Option<&'a str>,
    ) -> HudObservation {
        if (frame.width, frame.height) != (mapper.raw_width, mapper.raw_height)
            || crate::region::Crop::new(frame, mapper.stage).is_none()
        {
            return HudObservation::default();
        }
        let mut turn = self.numbers.parse(finals, race_buttons, |r, s| printed_value(frame, mapper, r, s), &text);
        let energy = self.energy_bar.as_ref().and_then(|bar| bar.read(frame, mapper));
        if let Some((Some(pct), capacity, _)) = energy {
            turn.vital_pct.get_or_insert(pct);
            turn.observed_max_vital = capacity;
        }
        turn.mood = turn.mood.or_else(|| self.read_mood(frame, mapper, energy.map(|(_, _, width)| width)));
        let gain = |r| {
            let s = text(r)?;
            integer(s.strip_prefix('+').unwrap_or(s))
        };
        let count = |markers: &[ColorMarker]| {
            if markers.is_empty() {
                return None;
            }
            markers
                .iter()
                .try_fold(0, |n, m| Some(n + usize::from(m.observe(frame, mapper)?)))
        };
        let training = self.training.each_ref().map(|t| TrainingProjection {
            stat_gains: t.stat_gains.map(gain),
            skill_pt_gain: gain(t.skill_pt_gain),
            friend_count: count(&t.friend_badges),
            rainbow_count: count(&t.rainbow_badges),
        });
        HudObservation { turn, training }
    }
}

impl TurnLayout {
    /// Read a single frame's OCR boxes. Only one box center may occupy a field.
    pub fn observe(
        &self,
        mapper: &ViewportMapper,
        boxes: &[OcrTextBox],
        min_confidence: f32,
    ) -> VisionTurnObservation {
        if !(0.0..=1.0).contains(&min_confidence) {
            return VisionTurnObservation::default();
        }
        self.parse(self.finals_race(mapper, boxes, min_confidence, |_| None), false, |_, s| whole_value(s),
            |region| single_label(region?.pixels(mapper)?, boxes, min_confidence))
    }

    /// `read_crop` reads the whole goal line again when the page boxes miss the
    /// stage or hold a weak piece. Weak noise must not hide a clear stage.
    fn finals_race(
        &self,
        mapper: &ViewportMapper,
        boxes: &[OcrTextBox],
        min_confidence: f32,
        read_crop: impl FnOnce(AnchoredRegion) -> Option<OcrTextBox>,
    ) -> Option<u16> {
        let goal = self.finals_goal?;
        let rect = goal.pixels(mapper)?;
        let mut parts: Vec<_> = boxes.iter().filter(|b| b.centered_in(rect)).collect();
        parts.sort_by_key(|b| b.rect_px.x);
        let texts: Vec<_> = parts.into_iter().map(|b| b.confident_text(min_confidence)).collect();
        // An unread piece separates its neighbours: 总决赛 + ? + 决赛 can be the semifinal.
        let stage = texts.split(Option::is_none)
            .find_map(|run| calendar::finals_race_turn(&run.iter().copied().flatten().collect::<String>()));
        if stage.is_some() && texts.iter().all(Option::is_some) {
            return stage;
        }
        read_crop(goal)
            .and_then(|line| calendar::finals_race_turn(line.confident_text(min_confidence)?))
            .or(stage)
    }

    fn parse<'a>(
        &self,
        finals: Option<u16>,
        race_buttons: bool,
        read_value: impl Fn(AnchoredRegion, &str) -> Option<u16>,
        text: impl Fn(Option<AnchoredRegion>) -> Option<&'a str>,
    ) -> VisionTurnObservation {
        let countdown = text(self.turn_countdown);
        // The buttons stand in for a mark that was not read. A number contradicts them.
        let countdown = if race_buttons && countdown.is_none_or(|s| parse_countdown(s).is_none()) {
            Some(calendar::RACE_DAY)
        } else {
            countdown
        };
        VisionTurnObservation {
            vital_pct: text(self.vital_pct)
                .map(percent)
                .and_then(|s| {
                    if !s.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
                        return None;
                    }
                    s.parse::<f32>().ok()
                })
                .filter(|v| (0.0..=100.0).contains(v)),
            observed_max_vital: None,
            mood: text(self.mood)
                .and_then(integer)
                .filter(|m| (1..=5).contains(m)),
            turn: self.turn.iter().chain(&self.turn_variants)
                .find_map(|&r| {
                    let date = text(Some(r))?;
                    match finals.filter(|_| date.contains("总决赛")) {
                        Some(race) => calendar::finals_turn(race, countdown?),
                        None => parse_cn_calendar(date, countdown),
                    }
                })
                .or_else(|| parse_cn_calendar(text(self.turn_debut).filter(|s| calendar::is_debut_word(s))?, countdown)),
            skill_pt: self.skill_pt.iter().chain(&self.skill_pt_variants)
                .find_map(|&r| parse_skill_pt(text(Some(r))?)),
            five_status: std::array::from_fn(|i| {
                // The colour belongs to the field that holds the number.
                [self.five_status[i], self.five_status_variants[i]].into_iter().flatten()
                    .find_map(|r| read_value(r, text(Some(r))?))
            }),
            five_status_caps: self
                .five_status_caps
                .map(|r| text(r).and_then(parse_stat_cap)),
            training_failure_pct: self
                .training_failure_pct
                .map(|r| text(r).map(percent).and_then(integer).filter(|&p| p <= 100)),
            race_day: countdown.is_some_and(calendar::is_race_day),
        }
    }
}

#[cfg(test)]
#[path = "turn_reader_tests.rs"]
mod tests;
