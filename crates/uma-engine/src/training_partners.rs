//! Identify training partners from deck and portrait observations.

use uma_vision::{ObservedDeckSlot, ObservedPartner, ObservedTileDetail};

/// Training-page portraits in the same order as the UAF network. The last one
/// belongs to the scenario only when neither of her support cards is in the deck.
const NPC_PORTRAITS: [u32; 3] = [102, 103, 104];

/// Lookup sources shared by the sweep and offline frame replay.
#[derive(Default, Clone, Copy)]
pub struct PartnerReferences<'a> {
    pub cards: Option<&'a uma_brain::CardDatabase>,
    pub portraits: Option<&'a uma_vision::CardSignatureIndex>,
    /// The game itself has shown this deck, so everybody with a badge is in it.
    pub deck_seen: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PartnerId {
    Deck(usize),
    Npc(usize),
}

impl PartnerReferences<'_> {
    pub(crate) fn card_type(&self, id: u32) -> Option<u8> {
        u8::try_from(self.cards?.card_type(i32::try_from(id).ok()?)?).ok()
    }

    /// A hint can hide a bond after the training rewards have settled. On a
    /// card's own training that bar decides whether friendship is active.
    /// Keep the page open for both the ordinary and the read-ahead sweep.
    pub(crate) fn partners_unsettled(&self, tracker: &crate::vision_career::VisionCareerTracker, tile: &ObservedTileDetail) -> bool {
        let ctx = TileEvalCtx::new(*self, &tracker.deck_slots);
        let has_group = ctx.types.contains(&Some(6));
        tile.partners.iter().filter(|p| p.occupied).any(|p| {
            let ring = has_group && p.ring.is_none();
            let bond = p.bond_pct.is_none();
            if !ring && !bond {
                return false;
            }
            let scores = ctx.scores(p, &tracker.partner_vectors);
            match ctx.identify(p, &scores, ctx.by_portrait(&scores)) {
                Some(PartnerId::Deck(s)) => {
                    let group = ctx.types[s] == Some(6);
                    if group && ring { return true; }
                    let Some((db, card)) = self.cards.zip(tracker.deck_slots[s].as_ref()) else { return false };
                    let Some((id, lb)) = card.card_id.zip(card.limit_break) else { return false };
                    let shining = if group { p.ring } else { p.is_rainbow };
                    bond && db.uaf_training_needs_bond(id as i32, lb, tile.slot, shining)
                }
                Some(PartnerId::Npc(s)) => bond && s == 2 && ctx.restored_role_matches(p) == Some(true),
                None => ring && p.card_type == Some(6),
            }
        })
    }

    /// Which cards of the deck are group cards.
    pub(crate) fn groups(&self, deck: &[Option<ObservedDeckSlot>; 6]) -> [Option<bool>; 6] {
        deck.each_ref().map(|slot| Some(self.card_type(slot.as_ref()?.card_id?)? == 6))
    }
}

/// How much each person looks like the portrait, at the alignment that suits them best.
struct Scores {
    /// The staff were stored from the page itself, so only the exact place counts.
    npcs: [Option<f32>; 3],
    live: [Option<f32>; 6],
    indexed: [Option<f32>; 6],
    /// `indexed` at the exact place only.
    exact: [Option<f32>; 6],
}

struct TileEvalCtx<'a> {
    refs: PartnerReferences<'a>,
    ids: [Option<u32>; 6],
    has_ryoka_card: Option<bool>,
    types: [Option<u8>; 6],
}

const LIVE_MATCH: f32 = 0.84;
/// In the recorded frames Ryoka scores at least 0.96. Cards reach 0.70 of the reporter.
const STAFF_MATCH: f32 = 0.85;
/// By this much a portrait has to look more like somebody outside the deck.
const STRANGER_MARGIN: f32 = 0.12;

fn clear(best: f32, second: f32) -> bool {
    (best >= 0.62 && best - second >= 0.14) || (best >= 0.78 && best - second >= 0.08)
}

fn best<const N: usize>(scores: &[Option<f32>; N]) -> Option<(usize, f32)> {
    scores.iter().enumerate().filter_map(|(i, &s)| Some((i, s?))).max_by(|a, b| a.1.total_cmp(&b.1))
}

/// Only deck cards carry a type badge, so it settles the card without the
/// portrait unless the deck holds several cards of that type.
fn by_badge(types: &[Option<u8>; 6], badge: Option<u8>) -> Option<Vec<usize>> {
    let badge = badge?;
    if types.contains(&None) {
        return None;
    }
    let slots: Vec<usize> = (0..6).filter(|&i| types[i] == Some(badge)).collect();
    (!slots.is_empty()).then_some(slots)
}

fn alignments(part: &ObservedPartner) -> impl Iterator<Item = &[f32]> {
    part.portrait_vector.iter().chain(&part.portrait_shifted_vectors).map(Vec::as_slice)
}

fn likeness<'a>(portraits: impl Iterator<Item = &'a [f32]>, reference: &[f32]) -> Option<f32> {
    portraits.filter(|v| v.len() == reference.len() && !v.is_empty())
        .map(|v| uma_vision::card_matcher::cosine_similarity(v, reference))
        .filter(|s| s.is_finite()).reduce(f32::max)
}

impl<'a> TileEvalCtx<'a> {
    fn new(refs: PartnerReferences<'a>, deck: &[Option<ObservedDeckSlot>; 6]) -> Self {
        let ids = deck.each_ref().map(|s| s.as_ref()?.card_id);
        let types = ids.map(|id| refs.card_type(id?));
        let has_ryoka_card = crate::vision_career_uaf::deck_has_ryoka(deck);
        Self { refs, ids, types, has_ryoka_card }
    }

    fn staff_score(&self, part: &ObservedPartner, id: u32) -> Option<f32> {
        self.refs.portraits?.entry_vectors(id)
            .filter_map(|v| likeness(part.portrait_vector.iter().map(Vec::as_slice), v)).reduce(f32::max)
    }

    /// A restored deck does not establish which role Ryoka has in this career.
    /// A friend mark or an exposed rim can contradict it. An unreadable mark
    /// leaves her unnamed, without reporting a different career or writing a bond.
    fn restored_role_matches(&self, part: &ObservedPartner) -> Option<bool> {
        if !self.refs.deck_seen && let Some(in_deck) = self.has_ryoka_card
            && self.staff_score(part, NPC_PORTRAITS[2]).is_some_and(|s| s >= STAFF_MATCH)
        {
            return match part.card_type {
                Some(5) => Some(in_deck),
                None if part.uncovered_rim => Some(!in_deck),
                _ => None,
            };
        }
        Some(true)
    }

    fn scores(&self, part: &ObservedPartner, cached: &[Option<Vec<f32>>; 6]) -> Scores {
        let entries = |id| self.refs.portraits.into_iter().flat_map(move |index| index.entry_vectors(id));
        Scores {
            npcs: NPC_PORTRAITS.map(|id| {
                if id == NPC_PORTRAITS[2] && self.has_ryoka_card != Some(false) {
                    return None;
                }
                self.staff_score(part, id)
            }),
            live: cached.each_ref().map(|v| likeness(part.portrait_vector.iter().map(Vec::as_slice), v.as_deref()?)),
            indexed: self.ids.map(|id| entries(id?).filter_map(|v| likeness(alignments(part), v)).reduce(f32::max)),
            exact: self.ids.map(|id| entries(id?)
                .filter_map(|v| likeness(part.portrait_vector.iter().map(Vec::as_slice), v)).reduce(f32::max)),
        }
    }

    fn identify(&self, part: &ObservedPartner, scores: &Scores, portrait: Option<PartnerId>) -> Option<PartnerId> {
        // A badge cannot break a close contest with staff: they have no badge.
        let staff = best(&scores.npcs);
        let settled = self.refs.deck_seen && portrait.is_some() || matches!(portrait, Some(PartnerId::Npc(_)));
        match by_badge(&self.types, part.card_type).filter(|_| !settled).as_deref() {
            _ if portrait.is_none() && staff.is_some_and(|(_, s)| s >= STAFF_MATCH) => None,
            // A portrait that clearly shows another card means one of the two is misread.
            Some(&[only]) => Some(PartnerId::Deck(only)).filter(|own| portrait.is_none_or(|p| p == *own)),
            Some(slots) => scores.within(slots),
            // Without any reference the crop of the deck page is all there is.
            None if best(&scores.strongest()).is_none() && staff.is_none() => part.deck_slot
                .filter(|&s| s < 6).map(PartnerId::Deck).or_else(|| part.npc_slot.map(PartnerId::Npc)),
            // A card of another type than the badge is somebody else.
            None => portrait.filter(|p| match *p {
                PartnerId::Deck(s) => settled || part.card_type.is_none() || self.types[s].is_none() || self.types[s] == part.card_type,
                PartnerId::Npc(_) => true,
            }),
        }
    }

    /// Whom the portrait shows without the help of the badge.
    fn by_portrait(&self, scores: &Scores) -> Option<PartnerId> {
        let deck = scores.strongest();
        let top = best(&deck);
        if let Some((slot, score)) = best(&scores.npcs) {
            let second = scores.npcs.iter().enumerate().filter_map(|(i, &s)| if i == slot { None } else { s })
                .chain(top.map(|(_, s)| s)).fold(0.0, f32::max);
            if score >= STAFF_MATCH && score - second >= 0.12 {
                return Some(PartnerId::Npc(slot));
            }
        }
        let (slot, _) = top?;
        let others = || (0..6).filter(|&i| i != slot);
        let next_live = others().filter_map(|i| scores.live[i]).fold(0.0, f32::max);
        let next_index = others().filter_map(|i| scores.indexed[i])
            .chain(scores.npcs.into_iter().flatten()).fold(0.0, f32::max);
        let complete = others().all(|i| {
            self.ids[i].is_none() || self.types[i] != self.types[slot] || deck[i].is_some()
        });
        // Preserve the independent margins for cached and indexed references.
        let from_live = scores.live[slot]
            .is_some_and(|v| v >= LIVE_MATCH && v - next_live.max(next_index) >= 0.08);
        let from_index = complete && scores.indexed[slot]
            .is_some_and(|v| v - next_live >= 0.08 && (v >= 0.78 && v - next_index >= 0.12
                // Without a badge to help, only the exact place gets by with less.
                || scores.exact[slot].is_some_and(|v| clear(v, next_index))));
        (from_live || from_index).then_some(PartnerId::Deck(slot))
    }
}

impl Scores {
    fn strongest(&self) -> [Option<f32>; 6] {
        std::array::from_fn(|i| self.live[i].into_iter().chain(self.indexed[i]).reduce(f32::max))
    }

    // Only the nominal crop is saved. A shifted match may identify the card even
    // when the nominal crop is tied with another card or the reporter.
    fn can_learn(&self, slot: usize) -> bool {
        let others = self.strongest().into_iter().enumerate()
            .filter_map(|(i, score)| (i != slot).then_some(score).flatten())
            .chain(self.npcs.into_iter().flatten());
        self.exact[slot].is_some_and(|s| s >= LIVE_MATCH && clear(s, others.fold(0.0, f32::max)))
    }

    /// The clear best match among cards that share a type badge.
    fn within(&self, slots: &[usize]) -> Option<PartnerId> {
        let deck = self.strongest();
        let mut ranked = slots.iter().map(|&s| Some((deck[s]?, s))).collect::<Option<Vec<_>>>()?;
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
        let (score, slot) = *ranked.first()?;
        clear(score, ranked.get(1)?.0).then_some(PartnerId::Deck(slot))
    }
}

impl PartnerReferences<'_> {
    /// The badge narrows the candidates, then the portrait decides. The stored portraits are
    /// framed a little differently from the page, each in its own way, so everybody is compared
    /// at their own best alignment. A tie names nobody.
    pub fn resolve_tile_partners(
        &self,
        deck: &[Option<ObservedDeckSlot>; 6],
        cached: &mut [Option<Vec<f32>>; 6],
        tile: &mut ObservedTileDetail,
    ) {
        let ctx = TileEvalCtx::new(*self, deck);
        let types = ctx.types;
        let group = types.map(|ty| ty.map(|ty| ty == 6));
        for part in tile.partners.iter_mut().filter(|p| p.occupied) {
            if ctx.restored_role_matches(part) != Some(true) {
                (part.deck_slot, part.npc_slot) = (None, None);
                continue;
            }
            let scores = ctx.scores(part, cached);
            let portrait = ctx.by_portrait(&scores);
            let named = ctx.identify(part, &scores, portrait);
            (part.deck_slot, part.npc_slot) = (None, None);
            match named {
                Some(PartnerId::Npc(s)) => {
                    part.npc_slot = Some(s);
                    part.card_type = None;
                }
                Some(PartnerId::Deck(s)) => {
                    part.deck_slot = Some(s);
                    part.card_type = types[s].or(part.card_type);
                    if portrait == named
                        && cached[s].is_none()
                        && part.has_hint == Some(false)
                        && part.ring == Some(false)
                        && scores.can_learn(s)
                        && let Some(v) = &part.portrait_vector
                    {
                        cached[s] = Some(v.clone());
                    }
                }
                None => {}
            }
            // Type and bond tell it for every other card. Without a group in the deck the ring
            // says nothing new, and it must not make two readings differ.
            part.ring = part.ring.filter(|_| group.iter().any(|g| *g != Some(false)));
            if part.deck_slot.is_some_and(|s| group[s] == Some(true)) {
                part.is_rainbow = part.ring;
            }
        }
    }

    /// Somebody with a type badge is on the training who is not in this deck. Cards of one
    /// character share the portrait, so another card of a character in the deck is only noticed
    /// when the deck has no card of its type.
    pub(crate) fn sees_stranger(&self, deck: &[Option<ObservedDeckSlot>; 6], tile: &ObservedTileDetail) -> bool {
        let Some(index) = self.portraits else { return false };
        let ctx = TileEvalCtx::new(*self, deck);
        if ctx.ids.contains(&None) {
            return false;
        }
        tile.partners.iter().filter(|p| p.occupied && p.npc_slot.is_none()).any(|part| {
            match ctx.restored_role_matches(part) {
                Some(true) => {}
                Some(false) => return true,
                None => return false,
            }
            if part.card_type.is_none() {
                return false;
            }
            if !ctx.types.contains(&None) && !ctx.types.contains(&part.card_type) {
                return true;
            }
            let score = |id| index.entry_vectors(id).filter_map(|v| likeness(alignments(part), v)).reduce(f32::max);
            let own = ctx.ids.into_iter().flatten().filter_map(score).fold(0.0, f32::max);
            index.entries.iter().filter(|e| !NPC_PORTRAITS.contains(&e.id))
                .filter_map(|e| likeness(alignments(part), &e.vector))
                .any(|v| v >= 0.78 && v - own >= STRANGER_MARGIN)
        })
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod ring_tests;
