//! What the player did with a turn. No tap of theirs is seen, so the last page of the turn
//! suggests it, and the level totals of the next turn have to agree.
use crate::ObservedControls;
use crate::vision_career::VisionCareerTracker;
use crate::vision_uaf_state::{PendingUafAction, PendingUafActionKind as Kind, VisionUafHistory};
use uma_core::SceneId;
use uma_vision::race_list_scan::ObservedRaceGrade;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Lobby,
    Training(u8),
    Outing,
    Race,
}

#[derive(Debug, Default)]
pub(super) struct Played {
    /// The last page of this turn that can end it.
    page: Option<(u16, Page)>,
    /// A rest result seen between the last turn page and the new date.
    rested: Option<u16>,
    /// The trainings as they were when all five showed what they are worth. The page flashes
    /// when one is started, and nothing can be read from it then.
    board: Option<(u16, Option<u8>, [Kind; 5])>,
    /// Totals of the new turn were not all read when it began.
    doubted: Option<Box<VisionUafHistory>>,
    /// The turn and the count printed by the last retry question.
    retry: Option<(u16, Option<u8>)>,
}

impl super::FollowSession {
    pub(crate) fn note_rest(&mut self, turn: u16) {
        self.played.rested = Some(turn);
    }
}

impl Played {
    #[cfg(test)]
    pub(super) fn training(&self) -> Option<u8> {
        self.page.and_then(|(_, page)| if let Page::Training(slot) = page { Some(slot) } else { None })
    }

    pub(super) fn note_selected(&mut self, slot: usize) {
        if let Some((_, page @ Page::Training(_))) = &mut self.page {
            *page = Page::Training(slot as u8);
        }
    }

    pub(super) fn note(&mut self, tracker: &mut VisionCareerTracker, scene: SceneId, controls: &ObservedControls) {
        let Some(turn) = tracker.bundle.as_ref().map(|b| b.turn) else { return };
        // A mandatory race has a lobby but no search. Read its numbers before
        // the rewards and before the race replaces the last page.
        if matches!(scene, SceneId::CultivationLobby | SceneId::Training)
            && !matches!(tracker.uaf.history.pending_action.as_ref().map(|a| &a.kind), Some(Kind::ObservedRace))
            && let Some(hud) = controls.hud_turn.as_ref().filter(|h| h.turn == Some(turn))
        {
            tracker.luck.read_result(turn, hud, totals(controls), controls.goal_race, &tracker.log);
        }
        let page = match scene {
            SceneId::CultivationLobby => Page::Lobby,
            SceneId::Training => match controls.selected_training.map(u8::try_from) {
                Some(Ok(slot @ 0..=4)) => Page::Training(slot),
                _ => return,
            },
            SceneId::Outing => Page::Outing,
            SceneId::RaceEntry => Page::Race,
            SceneId::AlarmPrompt => {
                self.retry = Some((turn, controls.alarm.used_in_run));
                return;
            }
            _ => return,
        };
        self.page = Some((turn, page));
        self.rested = None;
        if scene == SceneId::Training {
            self.keep_board(tracker, turn);
        }
        // The race page after the question means that the race is run again.
        if page == Page::Race && let Some((_, before)) = self.retry.take_if(|(asked, _)| *asked == turn) {
            tracker.note_alarm_receipt(crate::runtime_parity::receipts::AlarmUse { turn, before });
        }
    }

    /// A swap replaces the board even if some of the new gains stay hidden.
    fn board_for(&self, turn: u16, history: &VisionUafHistory) -> Option<&[Kind; 5]> {
        let (seen, left, kinds) = self.board.as_ref()?;
        let Kind::Train { training_colors, .. } = &kinds[0] else { return None };
        (*seen == turn && *left == history.cards_left && *training_colors == history.training_colors).then_some(kinds)
    }

    fn keep_board(&mut self, tracker: &VisionCareerTracker, turn: u16) {
        let history = &tracker.uaf.history;
        if history.training_colors.contains(&None) || (0..5).any(|i| history.level_gain(i, turn).is_none()) {
            return;
        }
        let old = self.board_for(turn, history);
        let kinds = std::array::from_fn(|slot| {
            let new = tracker.training_kind(slot as u8).expect("bound training board");
            let Some(old) = old.map(|kinds| &kinds[slot]) else { return new };
            // Cards and levels are the same, but the training itself has not been read again.
            match (&new, old) {
                (Kind::Train { training_colors: a, level_gains: b, fail_rate: None, .. },
                    Kind::Train { training_colors: c, level_gains: d, .. }) if (a, b) == (c, d) => old.clone(),
                _ => new,
            }
        });
        self.board = Some((turn, history.cards_left, kinds));
    }

    /// Called with the first page of the next turn, before the turn changes.
    pub(super) fn end_turn(&mut self, tracker: &mut VisionCareerTracker, controls: &ObservedControls) {
        let Some(turn) = tracker.bundle.as_ref().map(|b| b.turn) else { return };
        let page = self.page.filter(|(seen, _)| *seen == turn).map(|(_, page)| page);
        let next = controls.hud_turn.as_ref().and_then(|h| h.turn);
        // What the program sent itself before the player took over.
        let sent = tracker.uaf.history.pending_action.as_ref().map(|a| a.kind.clone());
        if next != Some(turn + 1) || sent.as_ref().is_some_and(Kind::is_committed) {
            return;
        }
        // A page that was opened afterwards says more.
        let sent = sent.filter(|_| matches!(page, None | Some(Page::Lobby)));
        let sent_rest = matches!(sent, Some(Kind::Rest));
        let page = page.or_else(|| sent.as_ref().map(|kind| match kind {
            Kind::Outing { .. } | Kind::OutingWithSomeone => Page::Outing,
            _ => Page::Lobby,
        }));
        let Some(page) = page else { return };
        let stats = controls.hud_turn.as_ref().map_or([None; 5], |h| h.five_status);
        let shown = totals(controls);
        let trainings = self.board_for(turn, &tracker.uaf.history).cloned()
            .or_else(|| (0..5).map(|slot| tracker.training_kind(slot)).collect::<Option<Vec<_>>>()?.try_into().ok());
        let mut ways = ways(tracker, page, trainings, &stats);
        let named = |kind: &Kind| !matches!(kind, Kind::Outing { is_friend: None } | Kind::OutingWithSomeone);
        if let Some(sent) = sent.filter(named) {
            ways.retain(|k| *k != sent);
            ways.insert(0, sent);
        }
        let after = |kind: &Kind| {
            let mut history = tracker.uaf.history.clone();
            history.pending_action = Some(PendingUafAction { turn1: turn, kind: kind.clone() });
            history.on_turn_advance(turn, turn + 1, stats);
            history.color_totals
        };
        // Levels that were not read leave the totals after an outing with her open, but not that she came.
        let history = &tracker.uaf.history;
        let hers = history.came_along(shown);
        let unavailable = history.friend_cannot_come(&tracker.deck_slots, turn);
        let alone = hers == Some(false) || unavailable;
        let with_her = |kind: &Kind| matches!(kind, Kind::Outing { is_friend: Some(true) });
        let proved = |kind: &&Kind| {
            if with_her(kind) { hers == Some(true) } else { alone && !shown.contains(&None) && after(kind) == shown }
        };
        let mut matches = ways.iter().filter(proved);
        let by_levels = matches.next();
        let fits = |kind: &&Kind| {
            hers != Some(!with_her(kind)) && !after(kind).iter().zip(shown).any(|(known, shown)| known.zip(shown).is_some_and(|(a, b)| a != b))
        };
        let doubted = by_levels.is_none() || shown.contains(&None);
        let chosen = match (by_levels, page) {
            (Some(rest @ Kind::Rest), Page::Training(slot)) =>
                rest_or_failed_training(rest, &ways, slot, stats[usize::from(slot)]),
            _ => by_levels.or_else(|| ways.first().filter(fits)),
        };
        if let Some(board) = &tracker.bundle {
            // History can follow a plausible action. The report needs separate proof.
            let only = by_levels.is_some() && matches.next().is_none();
            let candidate = chosen.filter(|kind| match kind {
                Kind::Train { slot, .. } => only || page == Page::Training(*slot)
                    || paid_training(tracker, *slot, &stats) == Some(true),
                Kind::Outing { is_friend: Some(true) } => !unavailable,
                // A solo outing without a picker and the infirmary can leave
                // the very same page and levels as a rest.
                Kind::Rest if !sent_rest && !uma_core::uaf_is_summer_camp(turn) => {
                    only && board.illness == Some(false) && history.outing_without_picker(&tracker.deck_slots).is_none()
                }
                _ => only,
            });
            // A result can precede the date, or an event can hide its numbers.
            // The report still verifies unchanged levels on the new date.
            let candidate = if self.rested == Some(turn) && matches!(page, Page::Lobby | Page::Training(_)) {
                Some(&Kind::Rest)
            } else { candidate };
            let failed = matches!((by_levels, candidate), (Some(Kind::Rest), Some(Kind::Train { .. })));
            tracker.luck.manual(board, history, candidate, failed, unavailable);
        }
        let history = &mut tracker.uaf.history;
        history.pending_action = None;
        if let Some(kind) = chosen.cloned() {
            if doubted {
                self.doubted = Some(Box::new(history.clone()));
            }
            history.pending_action = Some(PendingUafAction { turn1: turn, kind });
        }
    }

    /// The new turn has begun. Its totals still have to agree once they are read.
    pub(super) fn begin_turn(&mut self, tracker: &mut VisionCareerTracker) {
        if let Some(before) = self.doubted.take() {
            tracker.uaf.before_restored_action = Some(before);
        }
    }
}

/// A failed training leaves the same three totals as a rest. Without evidence
/// of either, let the next board's level gains distinguish the two.
fn rest_or_failed_training<'a>(rest: &'a Kind, ways: &'a [Kind], slot: u8, now: Option<u16>) -> Option<&'a Kind> {
    let selected = ways.iter().find(|k| matches!(k, Kind::Train { slot: s, .. } if *s == slot))?;
    match selected {
        Kind::Train { fail_rate: Some(0), .. } => Some(rest),
        Kind::Train { fail_rate: Some(1..), stat_before: Some(before), .. }
            if now.is_some_and(|after| after < *before) => Some(selected),
        _ => None,
    }
}

fn totals(controls: &ObservedControls) -> [Option<u16>; 3] {
    match (&controls.uaf.lobby, &controls.uaf.training) {
        (Some(lobby), _) => lobby.color_totals,
        (_, Some(training)) => training.color_totals,
        _ => [None; 3],
    }
}

fn paid_training(tracker: &VisionCareerTracker, slot: u8, after: &[Option<u16>; 5]) -> Option<bool> {
    let b = tracker.bundle.as_ref()?;
    let gains = b.tiles[usize::from(slot)].as_ref()?.stat_gains;
    (0..5).try_fold(true, |same, i| Some(same && b.stats[i]?.checked_add(gains[i]?)? == after[i]?))
}

/// Everything the turn can have ended with, the page's own answer first.
fn ways(tracker: &VisionCareerTracker, page: Page, trainings: Option<[Kind; 5]>, after: &[Option<u16>; 5]) -> Vec<Kind> {
    let train = |slot: u8| trainings.as_ref().map(|kinds| kinds[usize::from(slot)].clone());
    let has_friend = crate::vision_uaf_state::friend_slot(&tracker.deck_slots).is_some();
    // Before the deck is known only the totals can tell that she came along: every sport rises by one.
    let deck_unknown = tracker.deck_slots.iter().all(Option::is_none);
    let outing = |friend| Kind::Outing { is_friend: Some(friend) };
    // Trainings of one colour raise the same levels. The five numbers can still name one.
    let paid = |slot| paid_training(tracker, slot, after);
    // Even when the exact training is unknown, she was not there if every
    // linked tile shows that. A missing portrait is not evidence of absence.
    let uncertain = |mut kind: Kind| {
        if let Kind::Train { slot, color, training_colors, friend_on_tile, .. } = &mut kind {
            for (i, other) in training_colors.iter().enumerate() {
                if i == usize::from(*slot) || other != color { continue; }
                if *friend_on_tile != Some(false) || !matches!(train(i as u8), Some(Kind::Train { friend_on_tile: Some(false), .. })) {
                    *friend_on_tile = None;
                    break;
                }
            }
        }
        kind
    };
    let others = |first: Option<u8>| {
        let mut slots: Vec<u8> = (0..5).filter(|&slot| Some(slot) != first).collect();
        slots.sort_by_key(|&slot| paid(slot) != Some(true));
        slots.into_iter().filter_map(|slot| {
            let kind = train(slot)?;
            Some(if paid(slot) == Some(true) { kind } else { uncertain(kind) })
        }).collect::<Vec<_>>()
    };
    let mut ways = Vec::new();
    match page {
        Page::Race => return vec![Kind::RegisteredRace],
        Page::Outing => {
            ways.extend(has_friend.then(|| outing(true)));
            ways.push(outing(false));
            ways.extend(deck_unknown.then(|| outing(true)));
        }
        Page::Training(slot) => {
            // The five numbers can name another one that was selected between two pictures.
            let switched = paid(slot) == Some(false) && (0..5).any(|other| paid(other) == Some(true));
            let selected = train(slot);
            ways.extend(selected.clone().filter(|_| !switched));
            ways.extend(others(Some(slot)));
            ways.extend(selected.filter(|_| switched).map(uncertain));
            ways.push(Kind::Rest);
            ways.extend(has_friend.then(|| outing(true)));
        }
        Page::Lobby => {
            ways.push(Kind::Rest);
            ways.extend(has_friend.then(|| outing(true)));
            ways.extend(others(None));
            ways.extend(deck_unknown.then(|| outing(true)));
        }
    }
    ways
}

/// The race the list has selected is the one that will be run.
pub(super) fn selected_race(
    controls: &ObservedControls, turn: u16, catalog: Option<&uma_brain::GameCatalog>,
) -> Option<(u32, Option<ObservedRaceGrade>)> {
    let list = controls.race_list.as_ref()?;
    let mut picked = list.cards.iter().filter(|card| card.is_selected);
    let card = picked.next().filter(|_| picked.next().is_none())?;
    Some((crate::vision_race::match_card_to_catalog(card, turn, catalog?)?, card.grade))
}

#[cfg(test)]
#[path = "played_tests.rs"]
mod tests;
