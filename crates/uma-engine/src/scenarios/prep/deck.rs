use super::*;

const MAX_FRIEND_PICKER_SCROLLS: u8 = 12;
/// Two seconds of capture. A list that has not changed by then never took the tap.
const PICK_LOST_FRAMES: u64 = 40;

#[derive(Debug, Default)]
pub(super) struct Picker {
    targets: Vec<u32>,
    // Keep only the configured priority across pages. Coordinates, duplicate
    // flags and qualification evidence must always come from a visible row.
    best_fallback: Option<usize>,
    rewinding: bool,
    /// The card we took from the list. Its row met every condition when it was tapped.
    pub(super) picked: Option<Pick>,
    last_picker_sig: Option<String>,
    same_sig_streak: u8,
    scrolls: u8,
    refreshes: u8,
    /// When the list was refreshed, and what it showed then.
    refreshed_from: Option<(u64, Option<String>)>,
    preset_from: Option<(u8, u64)>,
    filter: borrow_filter::BorrowFilter,
}

#[derive(Debug)]
pub(super) struct Pick {
    sent: u64,
    card_id: u32,
    confirmed: bool,
}

pub(crate) fn ordered_borrow_targets(cfg: &PrepConfig) -> Vec<u32> {
    let mut targets = Vec::new();
    for id in cfg
        .borrow_card_id
        .iter()
        .chain(&cfg.fallback_borrow_card_ids)
    {
        if !targets.contains(id) {
            targets.push(*id);
        }
    }
    targets
}

fn qualified(cfg: &PrepConfig, mlb: Option<bool>, friend: Option<bool>) -> bool {
    (!cfg.require_mlb_friend || mlb == Some(true))
        && (!cfg.prefer_friend_only || friend == Some(true))
}

impl Picker {
    fn begin_pass(&mut self, rewind_to: Option<usize>) {
        self.best_fallback = rewind_to;
        self.rewinding = rewind_to.is_some();
        self.scrolls = 0;
        self.last_picker_sig = None;
        self.same_sig_streak = 0;
    }

    pub(super) fn picked(&mut self, pick: Pick) {
        self.picked = Some(pick);
        self.begin_pass(None);
    }

    pub(super) fn preset_dispatched(&mut self, old: u8, frame_id: u64) {
        // A new preset needs its own slot-six evidence, even if the card ID is unchanged.
        *self = Self {
            preset_from: Some((old, frame_id)),
            ..Default::default()
        };
    }

    pub(super) fn refreshed(&mut self, frame: u64) {
        self.refreshes = self.refreshes.saturating_add(1);
        self.refreshed_from = Some((frame, self.last_picker_sig.take()));
        self.begin_pass(None);
    }

    pub(super) fn filtered(&mut self, frame: u64, step: borrow_filter::Step) {
        self.filter.sent(frame, step);
        if step == borrow_filter::Step::Apply {
            self.refreshed_from = Some((frame, self.last_picker_sig.take()));
            self.begin_pass(None);
        }
    }

    fn at_edge(&mut self, obs: &PrepObservation) -> bool {
        if obs.friend_picker_page_sig.is_some()
            && obs.friend_picker_page_sig == self.last_picker_sig
        {
            self.same_sig_streak = self.same_sig_streak.saturating_add(1);
        } else {
            self.same_sig_streak = 0;
        }
        self.last_picker_sig.clone_from(&obs.friend_picker_page_sig);
        self.same_sig_streak >= 2 || self.scrolls >= MAX_FRIEND_PICKER_SCROLLS
    }

    /// Whether the sixth place holds what the settings ask for. After our own pick only the green
    /// plus or another card says that it was lost.
    fn slot_filled(&self, cfg: &PrepConfig, obs: &PrepObservation, frame_id: u64) -> bool {
        let id = obs.observed_borrow_card_id;
        if let Some(pick) = self.picked.as_ref().filter(|pick| frame_id > pick.sent) {
            return !obs.friend_slot_empty && id.is_none_or(|id| id == pick.card_id);
        }
        let restricted = !self.targets.is_empty() || cfg.require_mlb_friend || cfg.prefer_friend_only;
        !obs.borrow_duplicate
            && if restricted {
                id.is_some_and(|id| self.targets.is_empty() || self.targets.contains(&id))
                    && qualified(cfg, obs.observed_borrow_mlb, obs.observed_borrow_is_friend)
            } else {
                id.is_some() || obs.confirm_button.is_some()
            }
    }
}

impl PrepFlow {
    fn select_support(
        state: &mut PrepDeckState,
        row: &FriendSupport,
        obs: &PrepObservation,
    ) -> ActionIntent {
        let intent = if row.selected {
            let Some(confirm) = obs.confirm_button else {
                return wait("await selected support on deck");
            };
            tap(confirm, "confirm selected friend support")
        } else {
            tap(row.target, "select qualifying friend support")
        };
        let Some(card_id) = row.card_id else {
            return intent;
        };
        state.propose(
            intent,
            Dispatch::Support(Pick { sent: state.frame_id, card_id, confirmed: row.selected }),
        )
    }

    /// The game takes the borrowed card back after every career, so an empty slot is filled by the
    /// borrow settings. Everything else stays as it is, and the game lights its start button only
    /// for a complete deck.
    fn preserved_deck(obs: &PrepObservation, state: &mut PrepDeckState) -> ActionIntent {
        if obs.friend_slot_empty {
            return Self::open_picker(obs, state);
        }
        Self::preserve_confirm(obs, "start with current deck")
    }

    fn open_picker(obs: &PrepObservation, state: &mut PrepDeckState) -> ActionIntent {
        obs.friend_slot_button.map_or_else(
            || wait("await friend support slot"),
            |p| state.propose(tap(p, "open friend support picker"), Dispatch::OpenPicker),
        )
    }

    pub(super) fn deck(
        cfg: &PrepConfig,
        obs: &PrepObservation,
        state: &mut PrepDeckState,
    ) -> ActionIntent {
        if let Some(page) = &obs.borrow_filter {
            return match state.picker.filter.set(page, obs) {
                Ok((target, step)) => state.propose(tap(target, "filter the friend support list"), Dispatch::Filter(step)),
                Err(reason) => wait(reason),
            };
        }
        if cfg.preserve_current_parents_and_deck && !obs.friend_picker_open {
            return Self::preserved_deck(obs, state);
        }
        if let Some(want) = cfg.deck_preset
            && !obs.friend_picker_open
            && obs.observed_deck_preset != Some(want)
        {
            if let Some((old, sent)) = state.picker.preset_from
                && obs.observed_deck_preset == Some(old)
                && state.frame_id.saturating_sub(sent) < navigation::CONTINUE_RETRY_FRAMES
            {
                return wait("await deck preset change");
            }
            let Some(button) = obs.deck_preset_button else {
                return wait("await configured deck preset");
            };
            let intent = tap(button, "select deck preset");
            return match obs.observed_deck_preset {
                Some(old) => state.propose(intent, Dispatch::Preset(old)),
                None => intent,
            };
        }
        Self::choose_support(cfg, obs, state)
    }

    fn choose_support(cfg: &PrepConfig, obs: &PrepObservation, state: &mut PrepDeckState) -> ActionIntent {
        let rows = &obs.observed_friend_supports;
        let picker = &mut state.picker;
        let targets = ordered_borrow_targets(cfg);
        if picker.targets != targets {
            *picker = Picker {
                targets,
                ..Default::default()
            };
        }
        let restricted = !picker.targets.is_empty()
            || cfg.require_mlb_friend
            || cfg.prefer_friend_only;
        let eligible = |s: &&FriendSupport| {
            !s.already_in_deck && qualified(cfg, Some(s.mlb), Some(s.is_friend))
        };
        let find = |id: u32| rows.iter().filter(eligible).find(|s| s.card_id == Some(id));
        let hit = if let Some(&primary) = picker.targets.first() {
            find(primary)
        } else {
            rows.iter()
                .filter(eligible)
                .find(|row| !obs.friend_picker_open || !restricted || row.card_id.is_some())
        };
        if obs.friend_picker_open {
            if let Some(pick) = &picker.picked {
                if !pick.confirmed
                    && state.frame_id > pick.sent
                    && let Some(row) = find(pick.card_id).filter(|row| row.selected)
                {
                    return Self::select_support(state, row, obs);
                }
                if state.frame_id.saturating_sub(pick.sent) < PICK_LOST_FRAMES {
                    return wait("await selected support on deck");
                }
                picker.picked = None;
            }
            if let Some(row) = hit {
                return Self::select_support(state, row, obs);
            }
            // Any card will do, but a filter can leave nobody at all.
            if (!picker.targets.is_empty() || obs.friend_picker_page_sig.as_deref() == Some(""))
                && let Some(next) = picker.filter.open(obs)
            {
                return match next {
                    Ok((target, step)) => state.propose(tap(target, "open the filters of the friend support list"), Dispatch::Filter(step)),
                    Err(reason) => wait(reason),
                };
            }
            if !restricted {
                return wait("await friend support list");
            }
            if let Some((sent, old)) = &picker.refreshed_from {
                // The rows from before stay for a moment after the tap, then there are none.
                let loading = obs.friend_picker_page_sig.is_none() || obs.friend_picker_page_sig == *old;
                if loading && state.frame_id.saturating_sub(*sent) < PICK_LOST_FRAMES {
                    return wait("await refreshed friend support list");
                }
                picker.refreshed_from = None;
            }
            let at_edge = picker.at_edge(obs);
            let visible = picker
                .targets
                .iter()
                .enumerate()
                .skip(1)
                .find_map(|(i, &id)| find(id).map(|row| (i, row)));
            if let Some((index, row)) = visible
                && picker.best_fallback.is_none_or(|best| index <= best)
            {
                if picker.rewinding || at_edge {
                    return Self::select_support(state, row, obs);
                }
                picker.best_fallback = Some(index);
            }
            if at_edge {
                if !picker.rewinding
                    && let Some(index) = picker.best_fallback
                {
                    picker.begin_pass(Some(index));
                } else if picker.refreshes >= cfg.max_friend_picker_refreshes {
                    return stop("configured borrow support card not found in friend list");
                } else if let Some(pt) = obs.friend_picker_refresh {
                    return state
                        .propose(tap(pt, "refresh friend support list"), Dispatch::Refresh);
                } else {
                    return wait("await the refresh button of the friend support list");
                }
            }
            return obs.friend_picker_scroll.map_or_else(
                || wait("await friend support list"),
                |mut sw| {
                    picker.scrolls += 1;
                    if picker.rewinding {
                        std::mem::swap(&mut sw.from, &mut sw.to);
                        sw.intent("rewind to qualifying friend support")
                    } else {
                        sw.intent("scroll friend support list")
                    }
                },
            );
        }
        picker.begin_pass(None);
        if restricted
            && let Some(row) = hit
            && !row.selected
        {
            return Self::select_support(state, row, obs);
        }
        if !picker.slot_filled(cfg, obs, state.frame_id) {
            return Self::open_picker(obs, state);
        }
        navigate(obs.confirm_button, "confirm deck")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_the_opening_list_ignored_is_sent_again() {
        let cfg = PrepConfig { borrow_card_id: Some(22), ..Default::default() };
        let mut state = PrepDeckState::default();
        let mut page = PrepObservation {
            friend_picker_open: true,
            observed_friend_supports: vec![FriendSupport {
                card_id: Some(22), mlb: true, is_friend: false,
                already_in_deck: false, target: (2, 3), selected: false,
            }],
            ..Default::default()
        };
        for (frame, tapped) in [(1, true), (2, false), (40, false), (41, true), (42, false)] {
            page.frame_id = frame;
            let intent = PrepFlow::decide_with_state(
                SceneId::PrepDeck, &cfg, &page, 0, &mut LegacyFilterState::default(), &mut state,
            );
            assert_eq!(matches!(intent, ActionIntent::Tap { x: 2, y: 3, .. }), tapped, "{frame}: {intent:?}");
            state.note_dispatched(frame, &intent);
        }
    }

    /// 26 December, 00:28:54: twelve swipes over an empty list before it was refreshed.
    #[test]
    fn a_list_that_fits_the_page_is_refreshed_without_a_swipe() {
        let cfg = PrepConfig { borrow_card_id: Some(11), require_mlb_friend: true, ..Default::default() };
        let mut state = PrepDeckState::default();
        let mut frame = 0;
        let mut look = |sig: Option<&str>| {
            frame += 1;
            let page = PrepObservation {
                frame_id: frame, friend_picker_open: true, friend_picker_refresh: Some((7, 7)),
                friend_picker_page_sig: sig.map(Into::into), ..Default::default()
            };
            let intent = PrepFlow::decide_with_state(
                SceneId::PrepDeck, &cfg, &page, 0, &mut LegacyFilterState::default(), &mut state,
            );
            state.note_dispatched(frame, &intent);
            match intent {
                ActionIntent::Tap { x: 7, y: 7, .. } => true,
                ActionIntent::Wait { .. } => false,
                other => panic!("{other:?}"),
            }
        };
        let two = Some("two rows");
        assert_eq!([two, two, two].map(&mut look), [false, false, true]);
        // The old rows fade, the list loads, and nobody offers a card.
        assert_eq!([two, two, two, None, None, Some(""), Some(""), Some("")].map(&mut look), [false, false, false, false, false, false, false, true]);
        // The same answer again is only believed after the list has had time to change.
        assert_eq!((0..42).position(|_| look(Some(""))), Some(41));
    }

    #[test]
    fn rewind_rechecks_earlier_support_before_tapping_new_coordinates() {
        let cfg = PrepConfig {
            borrow_card_id: Some(11),
            fallback_borrow_card_ids: vec![22, 33],
            require_mlb_friend: true,
            ..Default::default()
        };
        let mut state = PrepDeckState::default();
        let mut page = PrepObservation {
            friend_picker_open: true,
            friend_picker_refresh: Some((7, 7)),
            friend_picker_scroll: Some(ListSwipe {
                from: (5, 9),
                to: (5, 3),
                duration_ms: 300,
            }),
            observed_friend_supports: vec![FriendSupport {
                card_id: Some(22),
                mlb: true,
                is_friend: true,
                already_in_deck: false,
                target: (2, 3),
                selected: false,
            }],
            ..Default::default()
        };
        let mut next = |page: &mut PrepObservation, sig: &str| {
            page.frame_id += 1;
            page.friend_picker_page_sig = Some(sig.into());
            PrepFlow::decide_with_state(
                SceneId::PrepDeck,
                &cfg,
                page,
                0,
                &mut LegacyFilterState::default(),
                &mut state,
            )
        };
        assert!(matches!(
            next(&mut page, "top"),
            ActionIntent::Swipe { y1: 9, y2: 3, .. }
        ));
        page.observed_friend_supports[0].card_id = Some(33);
        for _ in 0..2 {
            assert!(matches!(
                next(&mut page, "end"),
                ActionIntent::Swipe { y1: 9, y2: 3, .. }
            ));
        }
        assert!(matches!(
            next(&mut page, "end"),
            ActionIntent::Swipe { y1: 3, y2: 9, .. }
        ));
        page.observed_friend_supports[0].card_id = Some(22);
        page.observed_friend_supports[0].mlb = false;
        assert!(matches!(
            next(&mut page, "middle"),
            ActionIntent::Swipe { y1: 3, y2: 9, .. }
        ));
        page.observed_friend_supports[0].mlb = true;
        page.observed_friend_supports[0].target = (8, 4);
        assert!(matches!(
            next(&mut page, "top"),
            ActionIntent::Tap { x: 8, y: 4, .. }
        ));
    }
}
