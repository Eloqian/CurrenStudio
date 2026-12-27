//! One card, read over as many views of its list as it takes.
use super::*;
use crate::scenarios::ListSwipe;
use uma_brain::factor_key;
use uma_vision::factor_scan::FactorViewport;

pub(super) const EXPAND: &str = "expand factor list";
pub(super) const SCROLL: &str = "scroll factor list";
pub(super) const REWIND: &str = "return to start of factor list";
const MOVING: &str = "await factor list movement";

/// The rows on screen from top to bottom, to tell one view from another.
pub(super) fn rows(fs: &ObservedFactorScreen) -> Vec<(String, u8)> {
    let colours = [
        (fs.blue_stat.map(|stat| stat.to_string()), fs.blue_stars),
        (fs.red_tag.clone(), fs.red_stars),
        // Unique skills often end in an ellipsis and a mark, which read differently
        // from picture to picture. Their words identify them.
        (fs.green_label.as_deref().map(|name| factor_key(name).chars().filter(|c| c.is_alphanumeric()).collect()), fs.green_stars),
    ];
    let whites = fs.white_factors.iter().map(|row| (factor_key(&row.name), row.stars));
    colours.into_iter().filter_map(|(name, stars)| Some((name?, stars))).chain(whites).collect()
}

/// Both show a blue or a red factor clearly, and not the same one.
pub(super) fn contradict(a: &ObservedFactorScreen, b: &ObservedFactorScreen) -> bool {
    let blue = |fs: &ObservedFactorScreen| fs.blue_stat.filter(|_| fs.blue_stars > 0).map(|stat| (stat, fs.blue_stars));
    let red = |fs: &ObservedFactorScreen| fs.red_tag.clone().filter(|_| fs.red_stars > 0).map(|tag| (tag, fs.red_stars));
    blue(a).zip(blue(b)).is_some_and(|(a, b)| a != b) || red(a).zip(red(b)).is_some_and(|(a, b)| a != b)
}

/// Adds what another view of the same list shows. No factor is on a card twice, so its
/// name tells whether a row is new.
pub(super) fn add(card: &mut ObservedFactorScreen, view: &ObservedFactorScreen) {
    if contradict(card, view) {
        // The coloured factors are the first rows, so this view starts the list of another card.
        *card = view.clone();
        return;
    }
    if card.blue_stat.is_none() || card.blue_stars == 0 {
        (card.blue_stat, card.blue_stars) = (view.blue_stat.or(card.blue_stat), view.blue_stars);
    }
    if card.red_tag.is_none() || card.red_stars == 0 {
        (card.red_tag, card.red_stars) = (view.red_tag.clone().or(card.red_tag.take()), view.red_stars);
    }
    if card.green_stars == 0 {
        (card.green_label, card.green_stars) = (view.green_label.clone().or(card.green_label.take()), view.green_stars);
    }
    for row in &view.white_factors {
        match card.white_factors.iter_mut().find(|old| factor_key(&old.name) == factor_key(&row.name)) {
            Some(old) if old.stars == 0 => old.stars = row.stars,
            Some(_) => {}
            None => card.white_factors.push(row.clone()),
        }
    }
    card.has_ura_factor |= view.has_ura_factor;
    card.unreadable_row |= view.unreadable_row;
}

pub(super) fn at_end(view: &FactorViewport) -> bool {
    view.expand_tap.is_none() && view.at_bottom == Some(true)
}

/// The rows, and whether the button that unfolds the rest is there.
type View = (Vec<(String, u8)>, bool);

#[derive(Default)]
pub(super) struct Coverage {
    card: Option<(u8, ObservedFactorScreen)>,
    /// The view the last gesture was made on, and whether it had already missed one.
    moved: Option<(View, bool)>,
}

impl Coverage {
    /// The card once its end was on screen, or what brings the next rows there.
    ///
    /// `stood`: this view had the time to come to rest. What is still unread by then stays
    /// unread, so every view ends in one gesture, which is repeated once if it was lost.
    pub(super) fn read(
        &mut self, index: u8, fs: &ObservedFactorScreen, stood: bool,
    ) -> Result<ObservedFactorScreen, ActionIntent> {
        if self.card.as_ref().is_some_and(|(of, _)| *of != index) {
            *self = Self::default();
        }
        let view = &fs.viewport;
        let shown = (rows(fs), view.expand_tap.is_some());
        let arrived = self.card.is_some() && at_end(view);
        let missed = self.moved.as_ref().filter(|(before, _)| !arrived && *before == shown).map(|&(_, again)| again);
        // The first view has to show the coloured factors. While it springs back they are cut.
        let cut = self.card.is_none() && view.at_top != Some(false) && (fs.blue_stat.is_none() || fs.red_tag.is_none());
        if !stood && (missed.is_some() || cut || fs.unreadable_row || shown.0.is_empty()) {
            return Err(wait(MOVING));
        }
        let stuck = missed == Some(true);
        if self.card.is_none() && view.at_top == Some(false) && !stuck && let Some(scroll) = view.scroll {
            // An earlier session may have left the list scrolled.
            self.moved = Some((shown, missed.is_some()));
            return Err(ListSwipe { from: scroll.to, to: scroll.from, duration_ms: scroll.duration_ms }.intent(REWIND));
        }
        let mut card = self.card.take().map_or_else(|| fs.clone(), |(_, card)| card);
        add(&mut card, fs);
        if !(at_end(view) || stuck) {
            let gesture = view.expand_tap.map(|pt| tap(pt, EXPAND)).or_else(|| {
                let scroll = view.scroll?;
                Some(ListSwipe { from: scroll.from, to: scroll.to, duration_ms: scroll.duration_ms }.intent(SCROLL))
            });
            if gesture.is_some() || !stood {
                self.card = Some((index, card));
                self.moved = gesture.is_some().then_some((shown, missed.is_some()));
                return Err(gesture.unwrap_or_else(|| wait(MOVING)));
            }
        }
        *self = Self::default();
        Ok(card)
    }
}
