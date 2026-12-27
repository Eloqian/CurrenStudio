use super::*;

/// Two seconds of capture. What has not come up by then never will: a portrait the game does not
/// let us choose, or a guest list nobody offers a match in.
const LOST_FRAMES: u64 = 40;

#[derive(Debug, Default)]
pub struct LegacySummary {
    /// Where the change of a parent begins, on the plus or on 更改.
    pub openers: [Option<Point>; 2],
    pub occupied: [bool; 2],
    /// 继续 is dark, so the game itself says that a parent is missing.
    pub incomplete: bool,
    pub recommend: Option<Point>,
}

#[derive(Debug)]
pub(super) enum ParentAction {
    /// Which slot, and whether it holds a parent already.
    Open(usize, bool),
    Pick(usize),
    Confirm(LegacyList),
}

#[derive(Debug, Default)]
pub(super) struct Parents {
    active: Option<(usize, bool)>,
    selected: Option<(u64, usize)>,
    decided: Option<(u64, LegacyList)>,
    filled: [Option<LegacyList>; 2],
    /// Today's borrows are used up, or no guest passes the filter. The second parent is an own one.
    no_guests: bool,
    empty_since: Option<u64>,
}

impl Parents {
    pub(super) fn dispatched(&mut self, frame: u64, action: ParentAction) {
        match action {
            ParentAction::Open(index, occupied) => {
                self.active = Some((index, occupied));
                self.selected = None;
            }
            ParentAction::Pick(index) => self.selected = Some((frame, index)),
            ParentAction::Confirm(list) => {
                self.selected = None;
                self.decided = Some((frame, list));
            }
        }
    }

    fn drop_guests(&mut self, why: &str) {
        self.no_guests = true;
        self.selected = None;
        self.empty_since = None;
        tracing::info!(why, public_event = "no guest parent, using an own one", "guest parent");
    }
}

impl PrepFlow {
    fn summary(cfg: &PrepConfig, obs: &PrepObservation, state: &mut PrepDeckState) -> ActionIntent {
        let Some(summary) = &obs.legacy_summary else {
            return wait("await legacy summary");
        };
        let parents = &mut state.parents;
        let own = cfg.legacy_self_filter.is_active();
        let guest = cfg.legacy_friend_filter.is_active() && !parents.no_guests;
        if !own && !cfg.legacy_friend_filter.is_active() {
            let empty = (0..2).any(|i| summary.openers[i].is_some() && !summary.occupied[i]);
            return match obs.confirm_button.filter(|_| !empty) {
                Some(confirm) => tap(confirm, "confirm preselected legacy"),
                None => navigate(summary.recommend, "recommend legacy pair"),
            };
        }
        if let Some((sent, list)) = parents.decided {
            let index = parents.active.map_or(0, |(index, _)| index);
            if state.frame_id <= sent || (!summary.occupied[index] && summary.openers[index].is_some()) {
                return wait("await filled legacy parent slot");
            }
            parents.filled[index] = Some(list);
            parents.decided = None;
        }
        for (index, opener) in summary.openers.iter().enumerate() {
            let replace = [own, guest][index] && parents.filled[index].is_none();
            if let Some(point) = opener
                && (replace || !summary.occupied[index])
            {
                return state.propose(
                    tap(*point, "open legacy parent slot"),
                    Dispatch::Parent(ParentAction::Open(index, summary.occupied[index])),
                );
            }
        }
        if (!own || parents.filled.contains(&Some(LegacyList::Own)))
            && (!guest || parents.filled[1] == Some(LegacyList::Friend))
        {
            return navigate(obs.confirm_button, "confirm selected legacy pair");
        }
        wait("await configured legacy slot opener")
    }

    pub(super) fn legacy(
        cfg: &PrepConfig,
        obs: &PrepObservation,
        filter: &mut LegacyFilterState,
        state: &mut PrepDeckState,
    ) -> ActionIntent {
        if cfg.preserve_current_parents_and_deck {
            // The game lights 继续 only for a complete pair. Nothing else is touched here.
            return if obs.legacy_summary.as_ref().is_some_and(|s| s.incomplete) {
                stop("preserve setup: parent slot empty")
            } else {
                Self::preserve_confirm(obs, "continue with current parents")
            };
        }
        if obs.legacy_filter_modal.is_none() && obs.legacy_list.is_none() {
            return Self::summary(cfg, obs, state);
        }
        let parents = &mut state.parents;
        if parents.decided.is_some() {
            return wait("await legacy decision result");
        }
        let modal = obs.legacy_filter_modal.as_ref();
        let list = modal.map_or(obs.legacy_list, |m| m.active_list).unwrap_or(LegacyList::Own);
        if modal.is_none() && let Some((index, occupied)) = parents.active {
            if list == LegacyList::Friend && obs.guest_allowance == Some(0) && !parents.no_guests {
                parents.drop_guests("borrows used up");
            }
            let wants_guest = index == 1 && cfg.legacy_friend_filter.is_active();
            if wants_guest && parents.no_guests && occupied {
                return navigate(obs.legacy_back, "keep the second parent");
            }
            let want = if wants_guest && !parents.no_guests { LegacyList::Friend } else { LegacyList::Own };
            if list != want {
                return navigate(obs.legacy_tabs[want.index()], "switch legacy roster");
            }
        }
        let active_filter = match list {
            LegacyList::Own => &cfg.legacy_self_filter,
            LegacyList::Friend => &cfg.legacy_friend_filter,
        };
        if let Some(intent) = filter.decide(list, active_filter, obs.legacy_filter_button, modal) {
            parents.selected = None;
            return intent;
        }
        if modal.is_some() {
            return wait("await closed legacy filter");
        }
        Self::choose_parent(state, obs, list)
    }

    /// The game sorts the list. The first portrait it frames after our tap, with 决定 lit, is taken.
    fn choose_parent(state: &mut PrepDeckState, obs: &PrepObservation, list: LegacyList) -> ActionIntent {
        let parents = &mut state.parents;
        let mut index = 0;
        if let Some((sent, tapped)) = parents.selected {
            if state.frame_id > sent && obs.legacy_highlight == Some(tapped) && let Some(decide) = obs.legacy_decide {
                return state.propose(
                    tap(decide, "confirm highlighted legacy parent"),
                    Dispatch::Parent(ParentAction::Confirm(list)),
                );
            }
            if state.frame_id.saturating_sub(sent) < LOST_FRAMES {
                return wait("await matching highlighted legacy parent");
            }
            index = tapped + 1;
        }
        if let Some(&portrait) = obs.legacy_candidates.get(index) {
            parents.empty_since = None;
            return state.propose(
                tap(portrait, "select legacy parent"),
                Dispatch::Parent(ParentAction::Pick(index)),
            );
        }
        if list == LegacyList::Own {
            return stop("no own parent passes the filter");
        }
        // A list that still loads is empty as well.
        let since = *parents.empty_since.get_or_insert(state.frame_id);
        if state.frame_id.saturating_sub(since) >= LOST_FRAMES {
            parents.drop_guests("nobody passes the filter");
        }
        wait("await legacy candidates")
    }
}
