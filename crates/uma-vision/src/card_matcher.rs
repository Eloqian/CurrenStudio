//! Card artwork signature matching, deck LB reading, and training partner bond inspection.

use serde::{Deserialize, Serialize};
use uma_core::{Frame, ViewportMapper};

use crate::{AnchoredRegion, ColorMarker, HsvRange, color_probe::hsv, region::Crop};

mod ring;
pub use ring::{FriendshipRing, RingMark};

/// Square resampling side for zero-mean unit-norm artwork signatures.
pub const CARD_SIG_SIDE: usize = 16;
const CARD_SIG_LEN: usize = CARD_SIG_SIDE * CARD_SIG_SIDE * 3;
const WHITE_SIG_LEN: usize = CARD_SIG_SIDE * CARD_SIG_SIDE;
const MIN_SIG_NORM: f32 = 16.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CardSignature {
    pub id: u32,
    pub vector: Vec<f32>,
}

mod grid;
pub use grid::*;
mod trainee_grid;
pub use trainee_grid::*;

impl CardSignature {
    /// Extract a blurred 16x16 pure-white descriptor (norm >= 0.8) for GM stat icons inside
    /// Red/Blue/Yellow crystals without specular or color interference.
    pub fn from_white_mask(
        frame: &Frame,
        mapper: &ViewportMapper,
        region: AnchoredRegion,
    ) -> Option<Vec<f32>> {
        if (frame.width, frame.height) != (mapper.raw_width, mapper.raw_height) {
            return None;
        }
        let crop = Crop::new(frame, region.pixels(mapper)?)?;
        let side = CARD_SIG_SIDE;
        let pixels = side * side;
        let mut grid = [0.0f32; CARD_SIG_SIDE * CARD_SIG_SIDE];
        for y in 0..side {
            for x in 0..side {
                let rgb = crop.sample(x, y, side, side);
                let mn = rgb[0].min(rgb[1]).min(rgb[2]);
                let mx = rgb[0].max(rgb[1]).max(rgb[2]);
                grid[y * side + x] = if mx - mn > 34.0 {
                    0.0
                } else {
                    ((mn - 220.0) / 35.0).clamp(0.0, 1.0)
                };
            }
        }
        let mut tmp = [0.0f32; CARD_SIG_SIDE * CARD_SIG_SIDE];
        for y in 0..side {
            for x in 0..side {
                let l = grid[y * side + x.saturating_sub(1)];
                let c = grid[y * side + x];
                let r = grid[y * side + (x + 1).min(side - 1)];
                tmp[y * side + x] = 0.25 * l + 0.5 * c + 0.25 * r;
            }
        }
        let mut raw = [0.0f32; CARD_SIG_SIDE * CARD_SIG_SIDE];
        for y in 0..side {
            for x in 0..side {
                let u = tmp[y.saturating_sub(1) * side + x];
                let c = tmp[y * side + x];
                let d = tmp[(y + 1).min(side - 1) * side + x];
                raw[y * side + x] = 0.25 * u + 0.5 * c + 0.25 * d;
            }
        }
        let mean = raw.iter().sum::<f32>() / pixels as f32;
        let mut vec: Vec<f32> = raw.into_iter().map(|v| v - mean).collect();
        let norm = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
        if !norm.is_finite() || norm < 0.8 {
            return None;
        }
        for v in &mut vec {
            *v /= norm;
        }
        Some(vec)
    }

    /// Extract a badge-masked circular 16x16 RGB signature (length 768) for training portraits.
    pub fn from_partner_portrait(
        frame: &Frame,
        mapper: &ViewportMapper,
        region: AnchoredRegion,
    ) -> Option<Vec<f32>> {
        if (frame.width, frame.height) != (mapper.raw_width, mapper.raw_height) {
            return None;
        }
        let crop = Crop::new(frame, region.pixels(mapper)?)?;
        let side = CARD_SIG_SIDE;
        let pixels = side * side;
        let mut keep = Vec::with_capacity(pixels);
        let mut ch = [Vec::with_capacity(pixels), Vec::with_capacity(pixels), Vec::with_capacity(pixels)];
        for y in 0..side {
            let dy = (y as f32 + 0.5) * 2.0 / side as f32 - 1.0;
            for x in 0..side {
                let dx = (x as f32 + 0.5) * 2.0 / side as f32 - 1.0;
                let badge_corner = (x < 5 && y < 5) || (x >= 11 && y < 5);
                let masked = badge_corner || (dx * dx + dy * dy) > 0.50;
                keep.push(!masked);
                let rgb = crop.sample(x, y, side, side);
                for c in 0..3 {
                    ch[c].push(rgb[c]);
                }
            }
        }
        let active = keep.iter().filter(|k| **k).count();
        if active == 0 {
            return None;
        }
        let mut vec = vec![0.0f32; CARD_SIG_LEN];
        for c in 0..3 {
            let mean = ch[c].iter().zip(&keep).filter(|(_, k)| **k).map(|(v, _)| *v).sum::<f32>()
                / active as f32;
            for i in 0..pixels {
                if keep[i] {
                    vec[c * pixels + i] = ch[c][i] - mean;
                }
            }
        }
        let norm = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
        if !norm.is_finite() || norm < MIN_SIG_NORM * 0.5 {
            return None;
        }
        for v in &mut vec {
            *v /= norm;
        }
        Some(vec)
    }
}

/// The rows below are blank, as if they had never been part of the picture.
fn upper_rows(vector: &[f32], rows: usize) -> Option<Vec<f32>> {
    const CHANNEL: usize = CARD_SIG_SIDE * CARD_SIG_SIDE;
    let kept = rows * CARD_SIG_SIDE;
    let mut upper = vec![0.0; CARD_SIG_LEN];
    if vector.len() != CARD_SIG_LEN || rows > CARD_SIG_SIDE {
        return None;
    }
    for (from, to) in vector.as_chunks::<CHANNEL>().0.iter().zip(upper.as_chunks_mut::<CHANNEL>().0) {
        let mean = from[..kept].iter().sum::<f32>() / kept as f32;
        to[..kept].iter_mut().zip(from).for_each(|(to, from)| *to = from - mean);
    }
    let norm = upper.iter().map(|v| v * v).sum::<f32>().sqrt();
    (norm.is_finite() && norm > 0.0).then(|| upper.into_iter().map(|v| v / norm).collect())
}

pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CardSignatureIndex {
    pub version: u32,
    pub side: usize,
    pub white_mask: bool,
    pub entries: Vec<CardSignature>,
}

impl CardSignatureIndex {
    /// Rejects ambiguous matches below `min_score` or within `min_margin` across distinct `id`s.
    pub fn match_vector(&self, query: &[f32], min_score: f32, min_margin: f32) -> Option<(u32, f32)> {
        let expected_len = if self.white_mask { WHITE_SIG_LEN } else { CARD_SIG_LEN };
        if self.side != CARD_SIG_SIDE || query.len() != expected_len || self.entries.is_empty() {
            return None;
        }
        let mut best_by_id: Vec<(u32, f32)> = Vec::new();
        for entry in &self.entries {
            if entry.vector.len() != expected_len {
                continue;
            }
            let score = cosine_similarity(query, &entry.vector);
            if let Some((_, best)) = best_by_id.iter_mut().find(|(id, _)| *id == entry.id) {
                *best = best.max(score);
            } else {
                best_by_id.push((entry.id, score));
            }
        }
        best_by_id.sort_by(|a, b| b.1.total_cmp(&a.1));
        let &(id, top) = best_by_id.first()?;
        let second = best_by_id.get(1).map_or(f32::NEG_INFINITY, |e| e.1);
        let margin_ok = second.is_infinite() || (top - second) >= min_margin;
        (top >= min_score && margin_ok).then_some((id, top))
    }

    /// Like `match_vector`, by the upper rows alone where a banner covers the lower ones.
    pub fn match_upper(&self, query: &[f32], rows: usize, min_score: f32, min_margin: f32) -> Option<(u32, f32)> {
        let entries = self.entries.iter()
            .map(|e| Some(CardSignature { id: e.id, vector: upper_rows(&e.vector, rows)? })).collect::<Option<_>>()?;
        Self { version: self.version, side: self.side, white_mask: false, entries }
            .match_vector(&upper_rows(query, rows)?, min_score, min_margin)
    }

    pub fn entry_vectors(&self, id: u32) -> impl Iterator<Item = &[f32]> {
        self.entries
            .iter()
            .filter(move |e| e.id == id)
            .map(|e| e.vector.as_slice())
    }

    pub fn match_region(
        &self,
        frame: &Frame,
        mapper: &ViewportMapper,
        region: AnchoredRegion,
        min_score: f32,
        min_margin: f32,
    ) -> Option<(u32, f32)> {
        let vec = if self.white_mask {
            CardSignature::from_white_mask(frame, mapper, region)?
        } else {
            CardSignature::from_region(frame, mapper, region)?
        };
        self.match_vector(&vec, min_score, min_margin)
    }
}

/// Match a portrait descriptor against deck slots (0..6) and NPCs (0..2) in one shared pool.
pub fn match_slot_vectors(
    query: &[f32],
    deck_vectors: &[Option<Vec<f32>>; 6],
    npc_vectors: &[Option<Vec<f32>>; 2],
    min_score: f32,
    min_margin: f32,
) -> (Option<usize>, Option<usize>) {
    if query.len() != CARD_SIG_LEN {
        return (None, None);
    }
    let mut best: Option<(bool, usize, f32)> = None;
    let mut second = f32::NEG_INFINITY;
    let candidates = deck_vectors
        .iter()
        .enumerate()
        .map(|(i, v)| (true, i, v))
        .chain(npc_vectors.iter().enumerate().map(|(i, v)| (false, i, v)));
    for (is_deck, idx, opt_vec) in candidates {
        let Some(cand) = opt_vec.as_deref() else {
            continue;
        };
        if cand.len() != CARD_SIG_LEN {
            continue;
        }
        let score = cosine_similarity(query, cand);
        if best.is_none_or(|(_, _, top)| score > top) {
            if let Some((_, _, prev_top)) = best {
                second = second.max(prev_top);
            }
            best = Some((is_deck, idx, score));
        } else {
            second = second.max(score);
        }
    }
    let Some((is_deck, idx, top)) = best else {
        return (None, None);
    };
    let margin_ok = second.is_infinite() || (top - second) >= min_margin;
    if top < min_score || !margin_ok {
        return (None, None);
    }
    if is_deck {
        (Some(idx), None)
    } else {
        (None, Some(idx))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeckSlotSpec {
    pub art_region: AnchoredRegion,
    pub lb_diamonds: [AnchoredRegion; 4],
    pub lb_filled: HsvRange,
    pub lb_empty: HsvRange,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeckGridLayout {
    pub slots: [DeckSlotSpec; 6],
}

#[derive(Debug, Clone, PartialEq)]
pub struct ObservedDeckSlot {
    pub slot: usize,
    pub card_id: Option<u32>,
    pub limit_break: Option<u8>,
    pub live_vector: Option<Vec<f32>>,
}

pub fn observe_deck_grid(
    frame: &Frame,
    mapper: &ViewportMapper,
    layout: &DeckGridLayout,
    index: Option<&CardSignatureIndex>,
) -> [ObservedDeckSlot; 6] {
    std::array::from_fn(|slot| {
        let spec = &layout.slots[slot];
        let live_vector = CardSignature::from_region(frame, mapper, spec.art_region);
        let card_id = live_vector
            .as_deref()
            .and_then(|v| index?.match_vector(v, 0.80, 0.12).map(|(id, _)| id));
        let limit_break = spec.lb_diamonds.iter().try_fold(0u8, |acc, &region| {
            let filled = ColorMarker {
                region,
                present: spec.lb_filled,
                absent: spec.lb_empty,
            }
            .observe(frame, mapper)?;
            Some(acc + u8::from(filled))
        });
        ObservedDeckSlot {
            slot,
            card_id,
            limit_break,
            live_vector,
        }
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BondBarSpec {
    pub region: AnchoredRegion,
    /// Four bond color tiers in ascending order: blue (<60), green (60..79), orange (80..99), max (100).
    pub tier_colors: [HsvRange; 4],
    pub track: HsvRange,
}

mod bond;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartnerSlotLayout {
    pub portrait: AnchoredRegion,
    pub bond_bar: Option<BondBarSpec>,
    #[serde(default)]
    pub type_badge: Option<AnchoredRegion>,
    pub hint_badge: Option<ColorMarker>,
    #[serde(default)]
    pub friendship_ring: Option<FriendshipRing>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ObservedPartner {
    pub occupied: bool,
    pub charge_pips: Option<u8>,
    pub deck_slot: Option<usize>,
    pub npc_slot: Option<usize>,
    pub card_type: Option<u8>,
    pub portrait_vector: Option<Vec<f32>>,
    pub portrait_shifted_vectors: Vec<Vec<f32>>,
    pub bond_pct: Option<u8>,
    pub low_bond: Option<bool>,
    pub has_hint: Option<bool>,
    /// The ring as the picture shows it, before anybody knows whose portrait it is.
    pub ring: Option<bool>,
    /// The friendship training of a group card. Every other card has it by type and bond.
    pub is_rainbow: Option<bool>,
}

/// Classify a support slot's top-left type badge (`0=Speed..4=Wit, 5=Friend/Group`).
pub fn classify_partner_type_badge(frame: &Frame, mapper: &ViewportMapper, region: AnchoredRegion) -> Option<u8> {
    let crop = region.crop(frame, mapper)?;
    let (mut sat, mut white, mut olive, mut buckets, mut total) = (0u32, 0u32, 0u32, [0u32; 5], 0u32);
    let (mut orange, mut yellow) = (0u32, 0u32);
    for rgb in crate::color_probe::samples(&crop) {
        total += 1;
        let c = hsv(rgb);
        white += u32::from(c.s <= 0.22 && c.v >= 0.88);
        if c.s >= 0.36 && c.v >= 0.45 {
            sat += 1;
            if (185.0..=230.0).contains(&c.h_deg) { buckets[0] += 1; }
            else if c.h_deg >= 349.0 || c.h_deg <= 16.0 { buckets[1] += 1; }
            else if (17.0..=46.0).contains(&c.h_deg) {
                buckets[2] += 1;
                // A badge is brighter than wood behind it.
                if c.s >= 0.55 && c.v >= 0.85 {
                    if c.h_deg >= 39.0 { yellow += 1; } else { orange += 1; }
                }
            } else if (318.0..=348.0).contains(&c.h_deg) { buckets[3] += 1; }
            else if (140.0..=180.0).contains(&c.h_deg) { buckets[4] += 1; }
            else if (65.0..=135.0).contains(&c.h_deg) { olive += 1; }
        }
    }
    if total == 0 || sat * 100 < total * 25 { return None; }
    if white * 100 >= total * 34 && olive * 100 >= total * 18 { return Some(5); }
    // The Power badge shades from orange. The Friend badge is one yellow with a large white face.
    // How much white there is besides depends on the wall behind.
    if yellow >= orange * 4 && yellow * 100 >= total * 18 && white * 100 >= total * 24 { return Some(5); }
    let (best_i, best_c) = buckets.iter().copied().enumerate().max_by_key(|(_, c)| *c)?;
    if olive > best_c && olive * 100 >= total * 20 { return Some(5); }
    (best_c * 100 >= total * 22).then_some(best_i as u8)
}

pub fn observe_partner_slot(
    frame: &Frame, mapper: &ViewportMapper, slot: &PartnerSlotLayout,
    deck_vectors: &[Option<Vec<f32>>; 6], npc_vectors: &[Option<Vec<f32>>; 2],
) -> Option<ObservedPartner> {
    inspect_partner(frame, mapper, slot, deck_vectors, npc_vectors, false)
}

/// The mark jumps now and then. Its region is the strip it covers in part both at rest and in the
/// air. Higher up stands the mood, which is as pink.
fn observe_hint(mark: &ColorMarker, frame: &Frame, mapper: &ViewportMapper) -> Option<bool> {
    let strip = mark.region.crop(frame, mapper)?;
    let (hits, total) = crate::color_probe::samples(&strip)
        .fold((0u32, 0u32), |(hits, total), rgb| (hits + u32::from(mark.present.contains(hsv(rgb))), total + 1));
    (total > 0).then_some(hits * 100 >= total * 12)
}

/// Staff and cached portraits use the original slot. The card library uses square
/// portraits, with the face a little to either side and usually above the slot centre.
/// Work in fractions of the mean side so the same grid fits every training row.
fn portrait_places(portrait: AnchoredRegion) -> impl Iterator<Item = AnchoredRegion> {
    use uma_core::viewport::CANONICAL_ASPECT;

    let [l, t, r, b] = portrait.corners;
    let side = ((r - l) + (b - t) / CANONICAL_ASPECT) / 2.0;
    let step = side / 40.0;
    [1.0, 1.05, 1.10].into_iter().flat_map(move |scale| {
        let radius = side * scale / 2.0;
        [-1.0, 0.0, 1.0].into_iter().flat_map(move |dx| {
            let x = (l + r) / 2.0 + dx * step;
            [-2.5, -1.5, -0.5, 0.5].into_iter().map(move |dy| {
                let y = (t + b) / 2.0 + dy * step * CANONICAL_ASPECT;
                let h = radius * CANONICAL_ASPECT;
                AnchoredRegion { corners: [x - radius, y - h, x + radius, y + h], zone: portrait.zone }
            })
        })
    })
}

pub(crate) fn inspect_partner(frame: &Frame, mapper: &ViewportMapper, slot: &PartnerSlotLayout,
    deck_vectors: &[Option<Vec<f32>>; 6], npc_vectors: &[Option<Vec<f32>>; 2], occupied: bool,
) -> Option<ObservedPartner> {
    let raw_vec = CardSignature::from_region(frame, mapper, slot.portrait);
    let masked_vec = CardSignature::from_partner_portrait(frame, mapper, slot.portrait);
    let (deck_slot, npc_slot) = raw_vec.as_deref()
        .map_or((None, None), |v| match_slot_vectors(v, deck_vectors, npc_vectors, 0.78, 0.10));
    let bond = slot.bond_bar.as_ref().and_then(|b| b.observe(frame, mapper));
    if !occupied && bond.is_none() && deck_slot.is_none() && npc_slot.is_none() { return None; }
    let card_type = slot.type_badge.and_then(|r| classify_partner_type_badge(frame, mapper, r));
    let portrait_shifted_vectors = if masked_vec.is_some() {
        portrait_places(slot.portrait)
            .filter_map(|place| CardSignature::from_partner_portrait(frame, mapper, place)).collect()
    } else {
        Vec::new()
    };
    Some(ObservedPartner {
        occupied: true,
        charge_pips: None,
        deck_slot,
        npc_slot,
        card_type,
        portrait_vector: masked_vec.or(raw_vec),
        portrait_shifted_vectors,
        bond_pct: bond.and_then(|(pct, _)| pct),
        low_bond: bond.map(|(_, low)| low),
        has_hint: slot.hint_badge.and_then(|m| observe_hint(&m, frame, mapper)),
        ring: slot.friendship_ring.and_then(|ring| ring.observe(frame, mapper)),
        is_rainbow: None,
    })
}


#[cfg(test)]
#[path = "card_matcher_tests.rs"]
mod tests;
