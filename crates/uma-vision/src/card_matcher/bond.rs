//! Segmented bond gauges and the max-bond badge.
use super::{BondBarSpec, Crop, Frame, ViewportMapper, hsv};

impl BondBarSpec {
    fn observe_row(&self, crop: &Crop<'_>, y: u32) -> Option<(u8, bool)> {
        let rect = crop.rect();
        let (mut filled, mut track, mut bright_bad) = (0u32, 0u32, 0u32);
        let mut dividers = 0u8;
        let mut in_divider = false;
        let mut tier_counts = [0u32; 4];
        let mut ft_seq = Vec::with_capacity(rect.width as usize);
        for x in 0..rect.width {
            let px = hsv(crop.rgb(x, y));
            let matched_tier = self.tier_colors.iter().position(|r| r.contains(px));
            let is_track = self.track.contains(px);
            match (matched_tier, is_track) {
                (Some(t), false) => {
                    filled += 1;
                    tier_counts[t] += 1;
                    ft_seq.push(true);
                    in_divider = false;
                }
                (None, true) => {
                    track += 1;
                    ft_seq.push(false);
                    in_divider = false;
                }
                _ if px.v <= 0.68 && px.s <= 0.72 => {
                    if !in_divider {
                        // Four internal joins separate the five segments. Several dark
                        // streaks near one end of a blue background are not a gauge.
                        let join = (5 * x + rect.width / 2) / rect.width;
                        if (1..5).contains(&join) && (5 * x).abs_diff(join * rect.width) <= rect.width / 4 {
                            dividers |= 1 << join;
                        }
                        in_divider = true;
                    }
                }
                _ => {
                    bright_bad += 1;
                    in_divider = false;
                }
            }
        }
        let divider_runs = dividers.count_ones();
        let ft = filled + track;
        if bright_bad > 0 || ft == 0 || ft * 4 < rect.width * 3 {
            return None;
        }
        // A short gray prefix on a colored background can pass the overall
        // ordering check. Without clear dividers, require a left-to-right
        // transition from fill to track, not just the presence of both colors.
        if divider_runs < 2 && !ft_seq.windows(2).any(|pair| pair == [true, false]) {
            return None;
        }
        let ordered = ft_seq.iter().enumerate().filter(|&(i, &f)| f == (i < filled as usize)).count();
        if ordered * 10 < ft_seq.len() * 9 {
            return None;
        }
        let dominant_tier = tier_counts.iter().enumerate().filter(|(_, c)| **c > 0)
            .max_by_key(|(_, c)| **c).map_or(0, |(i, _)| i);
        // The gold MAX label covers the center of the strip. Its shaded
        // strokes and the end cap are not empty track. Require gold at both
        // ends as well as a majority of gold pixels across the entire row.
        if tier_counts[3] * 2 > rect.width
            && [rect.width / 10, rect.width * 9 / 10].into_iter().all(|x| {
                self.tier_colors.iter().position(|r| r.contains(hsv(crop.rgb(x, y)))) == Some(3)
            })
        {
            return Some((100, false));
        }
        let pct = if ft < 100 && divider_runs >= 2 && filled > 0 && track > 0 {
            self.subpixel_percent(crop, y)?
        } else {
            (filled as f32 * 100.0 / ft as f32).round() as u8
        };
        Some((pct, dominant_tier < 2))
    }

    /// A column on a short bar can represent more than one point. Integrate
    /// the fill/track area at the anti-aliased edges of each segment with the
    /// same masks as the native scan. Native ordering and occlusion checks
    /// already passed, so interpolation cannot turn a rejected row into a hit.
    fn subpixel_percent(&self, crop: &Crop<'_>, y: u32) -> Option<u8> {
        let width = crop.rect().width as usize * 8;
        let mut fill = 0;
        let mut track = 0;
        for x in 0..width {
            let color = hsv(crop.sample(x, y as usize, width, crop.rect().height as usize));
            match (self.tier_colors.iter().any(|range| range.contains(color)), self.track.contains(color)) {
                (true, false) => fill += 1,
                (false, true) => track += 1,
                _ => {}
            }
        }
        (fill + track > 0).then(|| (fill as f32 * 100.0 / (fill + track) as f32).round() as u8)
    }

    /// Returns `(bond_pct, low_bond_flag)` when left-filled segments and dark track (with
    /// optional dark segment dividers) match cleanly without bright background contamination.
    pub fn observe(&self, frame: &Frame, mapper: &ViewportMapper) -> Option<(Option<u8>, bool)> {
        let crop = self.region.crop(frame, mapper)?;
        let h = crop.rect().height;
        if crop.rect().width == 0 || h == 0 {
            return None;
        }
        if let Some((pct, low)) = self.observe_row(&crop, h / 2) {
            return Some((Some(pct), low));
        }
        // Adjacent slot rainbow rings can graze one edge of the bar; fall back to clean interior rows.
        let top = (h >= 4).then(|| self.observe_row(&crop, h / 4)).flatten();
        let bot = (h >= 4).then(|| self.observe_row(&crop, (3 * h) / 4)).flatten();
        match (top, bot) {
            (Some((a, la)), Some((b, lb))) if la == lb && a.abs_diff(b) <= 5 => Some((Some(a), la)),
            (Some((a, la)), None) => Some((Some(a), la)),
            (None, Some((b, lb))) => Some((Some(b), lb)),
            _ => None,
        }
    }
}
