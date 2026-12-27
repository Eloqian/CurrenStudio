//! CN skill names, independent of the text recognizer and the circular suffix.
//! Compare the density of brown strokes with an offline-rendered open font.
use crate::region::Crop;
use serde::Deserialize;
use std::collections::BTreeMap;
use uma_core::{Frame, StageRect};

const SIDE: usize = 8;

#[derive(Deserialize)]
struct TitlePack {
    version: u8,
    stems: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(try_from = "TitlePack")]
pub struct SkillTitleIndex {
    by_length: BTreeMap<usize, Vec<(String, Vec<f32>)>>,
}

impl TryFrom<TitlePack> for SkillTitleIndex {
    type Error = String;

    fn try_from(pack: TitlePack) -> Result<Self, String> {
        if pack.version != 1 || pack.stems.is_empty() {
            return Err("invalid skill title pack".into());
        }
        let mut index = Self { by_length: BTreeMap::new() };
        for (stem, hex) in pack.stems {
            let n = stem.chars().count();
            if !(2..=16).contains(&n) || hex.len() != n * SIDE * SIDE || !hex.is_ascii() {
                return Err(format!("invalid skill title size for {stem}"));
            }
            let values = hex.chars()
                .map(|c| c.to_digit(16).map(|d| d as f32))
                .collect::<Option<Vec<_>>>()
                .and_then(normalize)
                .ok_or_else(|| format!("invalid skill title descriptor for {stem}"))?;
            index.by_length.entry(n).or_default().push((stem, values));
        }
        Ok(index)
    }
}

fn normalize(mut values: Vec<f32>) -> Option<Vec<f32>> {
    let mean = values.iter().sum::<f32>() / values.len() as f32;
    let mut sum = 0.0;
    for v in &mut values {
        *v -= mean;
        sum += *v * *v;
    }
    if sum <= f32::EPSILON {
        return None;
    }
    let inv = sum.sqrt().recip();
    values.iter_mut().for_each(|v| *v *= inv);
    Some(values)
}

fn stroke([r, g, b]: [f32; 3]) -> f32 {
    if r > g && g > b && g < 215.0 {
        ((r - g) / r - 0.06).max(0.0)
    } else {
        0.0
    }
}

/// Exclude padding, light halos and the thin ring. Stroke contrast is
/// relative to the red channel so a selected card can use the same template.
pub(super) fn stem_bounds(frame: &Frame, line: StageRect) -> Option<StageRect> {
    let crop = Crop::new(frame, line)?;
    let (mut x0, mut y0, mut x1, mut y1) = (line.width, line.height, 0, 0);
    for y in 0..line.height {
        for x in 0..line.width {
            if stroke(crop.rgb(x, y)) >= 0.26 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    let width = x1.checked_sub(x0)?;
    let height = y1.checked_sub(y0)?;
    (height >= SIDE as u32 && width >= height).then_some(StageRect {
        x: line.x + x0,
        y: line.y + y0,
        width,
        height,
    })
}

/// Area sampling preserves thin radicals at native resolution. Work in units
/// of 1/grid_size so partially covered pixels contribute to both cells.
fn descriptor(crop: &Crop<'_>, n: usize) -> Option<Vec<f32>> {
    let (w, h) = (crop.rect().width as usize, crop.rect().height as usize);
    let cols = n * SIDE;
    let mut values = Vec::with_capacity(cols * SIDE);
    for row in 0..SIDE {
        let (y0, y1) = (row * h, (row + 1) * h);
        for col in 0..cols {
            let (x0, x1) = (col * w, (col + 1) * w);
            let mut value = 0.0;
            for y in y0 / SIDE..y1.div_ceil(SIDE) {
                let dy = y1.min((y + 1) * SIDE) - y0.max(y * SIDE);
                for x in x0 / cols..x1.div_ceil(cols) {
                    let dx = x1.min((x + 1) * cols) - x0.max(x * cols);
                    value += (dx * dy) as f32 * stroke(crop.rgb(x as u32, y as u32));
                }
            }
            values.push(value);
        }
    }
    normalize(values)
}

impl SkillTitleIndex {
    /// A name candidate only. A single title can have several grades, several
    /// catalog IDs or both. No grade, price or tap is inferred by this method.
    pub fn recognize(&self, frame: &Frame, line: StageRect) -> Option<&str> {
        let bounds = stem_bounds(frame, line)?;
        let crop = Crop::new(frame, bounds)?;
        let aspect = bounds.width as f32 / bounds.height as f32;
        let (mut best, mut second, mut winner) = (0.0_f32, 0.0_f32, None);
        for (&n, group) in &self.by_length {
            if !(0.9..=1.4).contains(&(aspect / n as f32)) {
                continue;
            }
            let observed = descriptor(&crop, n)?;
            for (name, reference) in group {
                let score = observed.iter().zip(reference).map(|(a,b)| a * b).sum::<f32>();
                if score > best {
                    second = best;
                    best = score;
                    winner = Some(name.as_str());
                } else {
                    second = second.max(score);
                }
            }
        }
        // Similar prefixes (distances, seasons) need a clear runner-up gap.
        winner.filter(|_| best >= 0.70 && best - second >= 0.06)
    }
}
