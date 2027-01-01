//! Persisted cross-turn pure-vision state tracker for U.A.F. Ready! Set! GO! (`scenario_id = 7`).
//!
//! Zero fabricated history: unknown fields remain `None` until directly observed or provably
//! deduced from an earlier known invariant (e.g., Turn-1 start, monotonic loss deduction).

#[path = "vision_uaf_action.rs"]
mod action;
#[path = "vision_uaf_confirm.rs"]
mod confirm;
#[path = "vision_uaf_tiles.rs"]
mod tiles;
#[path = "vision_uaf_races.rs"]
mod races;
#[path = "vision_uaf_friend.rs"]
mod friend;
#[path = "vision_uaf_gap.rs"]
mod gap;
pub(crate) use action::{MAX_SPORT_GAIN, PendingUafAction, PendingUafActionKind, TurnEvidence};
pub(crate) use friend::{card_types, friend_on_tile, friend_slot, guests, places};
pub use gap::{FriendLost, FriendLostCause};
pub(crate) use races::{UafRaceResult, race_grade_code};

use uma_brain::{UafCardToken, UafNpcObservation, UafTurnInput};
use uma_core::{
    UAF_CONSULT_RESET_TURNS_1BASED, UAF_TOURNAMENT_TARGETS, UAF_TOURNAMENT_TURNS_1BASED,
    UafSportColor, UafTurnState, uaf_completed_tournaments,
};
use uma_vision::{ObservedDeckSlot, UafTournamentResultObservation};

const WIN_BONUS_STEPS: &[(u8, i16)] = &[(20, 17), (15, 12), (10, 7), (5, 3), (1, 1)];

/// What the tournaments that are over add to every training.
pub(crate) fn training_bonus(finished: &[Option<[u8; 3]>]) -> Option<i16> {
    let step = |wins: u8| WIN_BONUS_STEPS.iter().find_map(|&(thr, bonus)| (wins >= thr).then_some(bonus)).unwrap_or(0);
    let won: Vec<[u8; 3]> = finished.iter().copied().collect::<Option<_>>()?;
    Some((0..3).map(|color| step(won.iter().map(|wins| wins[color]).sum())).sum())
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct VisionUafHistory {
    pub sport_levels: [Option<u8>; 15],
    pub sport_level_last_turn: [Option<u16>; 15],
    pub color_totals: [Option<u16>; 3],
    pub consultations_remaining: Option<u8>,
    pub heat_active: [Option<bool>; 3],
    pub buff_num: [Option<u8>; 3],
    pub buff_activated: [Option<u8>; 3],
    pub last_turn_not_train: Option<bool>,
    pub win_history: [[[Option<bool>; 5]; 3]; 5],
    pub friend_stage: Option<u8>,
    pub friend_outings_used: Option<u8>,
    /// The outing button has shown a friend outing in this career.
    pub friend_badge_seen: bool,
    pub doubt: gap::FriendDoubt,
    #[serde(skip)]
    pub friend_badge: Option<bool>,
    /// She was not on the outing list of this turn.
    #[serde(skip)]
    pub friend_unlisted: bool,
    /// Evidence for the end of this turn, never an order to send it again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_action: Option<PendingUafAction>,
    /// Anti-thrash key `(turn1, consulted_steps)` — never loop on unreadable overview panels.
    pub panel_peek_attempted_key: Option<(u16, u8)>,
    pub consulted_steps_this_turn: u8,
    pub level_drift_dirty: bool,
    /// Every level follows from the last full overview, or the first turn, by
    /// actions whose effect was certain.
    pub levels_proved: bool,
    /// The turn whose own pages showed that every level is right.
    pub levels_confirmed_turn: Option<u16>,
    /// Calendar slots with a confirmed non-racing action, indexed by zero-based turn.
    pub non_race_turns: u128,
    pub races: std::collections::BTreeMap<u16, UafRaceResult>,
    pub training_colors: [Option<UafSportColor>; 5],
    pub tile_level_gains: [Option<u8>; 5],
    /// The consultations that were left when the cards in `training_colors` were read.
    #[serde(skip)]
    pub cards_left: Option<u8>,
}

impl VisionUafHistory {
    pub fn init_turn1(&mut self) {
        self.sport_levels = [Some(1); 15];
        self.sport_level_last_turn = [Some(1); 15];
        self.color_totals = [Some(5); 3];
        self.consultations_remaining = Some(3);
        self.heat_active = [Some(false); 3];
        self.buff_num = [Some(0); 3];
        self.buff_activated = [Some(0); 3];
        self.last_turn_not_train = Some(false);
        self.friend_stage = Some(0);
        self.friend_outings_used = Some(0);
        self.level_drift_dirty = false;
        self.levels_proved = true;
    }

    pub fn exact_color_sum(&self, color: usize) -> Option<u16> {
        let mut sum = 0u16;
        for s in 0..5 {
            sum = sum.saturating_add(u16::from(self.sport_levels[color * 5 + s]?));
        }
        Some(sum)
    }

    /// What a training raises its own sport by. Nothing on a page marks a sport that is at its limit.
    pub(crate) fn level_gain(&self, slot: usize, turn1: u16) -> Option<u8> {
        let full = || {
            let sport = self.training_colors[slot]?.index() * 5 + slot;
            (self.sport_levels[sport] == Some(100) && self.sport_level_last_turn[sport] == Some(turn1)).then_some(0)
        };
        self.tile_level_gains[slot].or_else(full)
    }

    /// The overview with the levels it hides. One on record counts if all others of its colour are as
    /// recorded and the five add up to the printed total. Without a record the total alone tells.
    pub(crate) fn fill_levels(&self, mut levels: [Option<u8>; 15], totals: [Option<u16>; 3]) -> [Option<u8>; 15] {
        for ((row, known), total) in levels.as_chunks_mut::<5>().0.iter_mut().zip(self.sport_levels.as_chunks::<5>().0).zip(totals) {
            let Some(total) = total else { continue };
            if row.iter().zip(known).any(|(seen, known)| seen.is_some() && known.is_some() && seen != known) {
                continue;
            }
            let read: u16 = row.iter().flatten().map(|&lv| u16::from(lv)).sum();
            let hidden: Vec<usize> = (0..5).filter(|&i| row[i].is_none()).collect();
            let recorded = hidden.iter().map(|&i| known[i].map(u16::from)).sum::<Option<u16>>();
            if recorded.is_some_and(|sum| read + sum == total) {
                for i in hidden { row[i] = known[i]; }
            } else if let ([i], None) = (&hidden[..], recorded) {
                row[*i] = total.checked_sub(read).and_then(|lv| u8::try_from(lv).ok()).filter(|lv| (1..=100).contains(lv));
            }
        }
        levels
    }

    pub fn recompute_heat_crossings(&mut self) {
        for c in 0..3 {
            let Some(tot) = self.color_totals[c] else {
                continue;
            };
            let new_act = (tot / 50) as u8;
            if let Some(old_act) = self.buff_activated[c] {
                if new_act > old_act {
                    let added = (new_act - old_act).saturating_mul(2);
                    if let Some(cur) = self.buff_num[c] {
                        self.buff_num[c] = Some(cur.saturating_add(added));
                    }
                    self.heat_active[c] = Some(true);
                    self.buff_activated[c] = Some(new_act);
                }
            } else {
                self.buff_activated[c] = Some(new_act);
            }
        }
    }

    pub fn sync_heat_and_buff(&mut self, heat: [Option<bool>; 3], charges: [Option<u8>; 3]) -> bool {
        let mut changed = false;
        for c in 0..3 {
            if let Some(n) = charges[c] {
                let next_act = Some(n > 0);
                if self.buff_num[c] != Some(n) || self.heat_active[c] != next_act {
                    self.buff_num[c] = Some(n);
                    self.heat_active[c] = next_act;
                    changed = true;
                }
            } else if heat[c] == Some(false) {
                if self.heat_active[c] != Some(false) || self.buff_num[c] != Some(0) {
                    self.heat_active[c] = Some(false);
                    self.buff_num[c] = Some(0);
                    changed = true;
                }
            } else if heat[c] == Some(true) {
                if self.heat_active[c] != Some(true) {
                    self.heat_active[c] = Some(true);
                    changed = true;
                }
                if self.buff_num[c] == Some(0) {
                    self.buff_num[c] = None;
                    changed = true;
                }
            }
        }
        changed
    }

    /// Levels do not change within a turn, so once they are confirmed a page that
    /// says otherwise is a misread.
    fn levels_settled(&self, turn1: u16) -> bool {
        self.levels_proved && self.levels_confirmed_turn == Some(turn1)
    }

    pub fn apply_color_totals(&mut self, turn1: u16, totals: [Option<u16>; 3]) -> bool {
        if self.levels_settled(turn1) {
            return false;
        }
        let mut changed = false;
        for c in 0..3 {
            if let Some(t) = totals[c].filter(|&v| v <= 500) {
                if self.color_totals[c] != Some(t) {
                    self.color_totals[c] = Some(t);
                    changed = true;
                }
                if let Some(sum) = self.exact_color_sum(c)
                    && sum != t
                {
                    self.level_drift_dirty = true;
                }
            }
        }
        self.recompute_heat_crossings();
        changed
    }

    pub fn apply_sport_levels(&mut self, turn1: u16, levels: [Option<u8>; 15], full_panel: bool) -> bool {
        // Only the overview shows all levels at once, and it overrules everything.
        if !full_panel && self.levels_settled(turn1) {
            return false;
        }
        let mut changed = false;
        let finished = uaf_completed_tournaments(turn1);
        if !full_panel && self.levels_proved
            && self.sport_levels.iter().zip(levels).any(|(old, seen)| seen.is_some() && *old != seen)
        {
            // One visible card disagrees, so none of the hidden ones is proved.
            self.levels_proved = false;
            self.sport_level_last_turn = [None; 15];
        }
        for (idx, raw) in levels.into_iter().enumerate() {
            if let Some(lv) = raw.filter(|&v| (1..=100).contains(&v)) {
                if self.sport_levels[idx] != Some(lv) {
                    self.sport_levels[idx] = Some(lv);
                    changed = true;
                }
                self.sport_level_last_turn[idx] = Some(turn1);
                let (c, s) = (idx / 5, idx % 5);
                for (n, (&thr, &day)) in UAF_TOURNAMENT_TARGETS.iter().zip(&UAF_TOURNAMENT_TURNS_1BASED).enumerate().take(finished) {
                    // A tournament changes no level, so the next turn still shows who had reached
                    // the target. Later a level below it proves a loss, because none ever falls.
                    if self.win_history[n][c][s].is_none() && (lv < thr || turn1 == day + 1) {
                        self.win_history[n][c][s] = Some(lv >= thr);
                        changed = true;
                    }
                }
            }
        }
        for c in 0..3 {
            let Some(sum) = self.exact_color_sum(c) else { continue };
            let panel_fresh = full_panel && (0..5).all(|s| levels[c * 5 + s].is_some_and(|v| (1..=100).contains(&v)));
            let all_fresh = !self.level_drift_dirty
                && (0..5).all(|s| self.sport_level_last_turn[c * 5 + s] == Some(turn1));
            if panel_fresh || all_fresh {
                if self.color_totals[c] != Some(sum) {
                    self.color_totals[c] = Some(sum);
                    changed = true;
                }
            } else if self.color_totals[c].is_some_and(|t| t != sum) {
                self.level_drift_dirty = true;
            }
        }
        if full_panel && levels.iter().all(|v| v.is_some_and(|n| (1..=100).contains(&n))) {
            self.level_drift_dirty = false;
            self.levels_proved = true;
            if changed {
                // Only totals that agree with the new levels confirm them.
                self.levels_confirmed_turn = None;
            }
        }
        self.recompute_heat_crossings();
        changed
    }

    pub fn record_tournament_result(&mut self, turn1: u16, obs: &UafTournamentResultObservation) -> bool {
        let idx = UAF_TOURNAMENT_TURNS_1BASED
            .iter()
            .position(|&tt| tt == turn1 || tt + 1 == turn1);
        let Some(n) = idx else { return false };
        let mut changed = false;
        // The list shows five sports at a time, the total covers all of them.
        // A sport is won from its target level, which the total must confirm.
        let reached = self.sport_levels.map(|lv| lv.map(|lv| lv >= UAF_TOURNAMENT_TARGETS[n]));
        let implied = match obs.total_wins {
            Some(15) => [Some(true); 15],
            Some(total) if reached.iter().all(Option::is_some)
                && reached.iter().filter(|r| **r == Some(true)).count() == usize::from(total) => reached,
            _ => [None; 15],
        };
        for (i, res) in obs.results.into_iter().enumerate() {
            if let Some(win) = res.or(implied[i]) {
                let (c, s) = (i / 5, i % 5);
                if self.win_history[n][c][s] != Some(win) {
                    self.win_history[n][c][s] = Some(win);
                    changed = true;
                }
            }
        }
        changed
    }

    fn invalidate_color_history(&mut self, affected: Option<UafSportColor>) {
        self.level_drift_dirty = true;
        self.levels_proved = false;
        for color in UafSportColor::ALL {
            if affected.is_none_or(|c| c == color) {
                let i = color.index();
                self.color_totals[i] = None;
                self.buff_num[i] = None;
                self.heat_active[i] = None;
                // A later total cannot date a crossing during an unobserved interval.
                self.buff_activated[i] = None;
            }
        }
    }

    fn invalidate_unknown_turn(&mut self, from: u16, to: u16, cause: FriendLostCause) {
        self.last_turn_not_train = None;
        self.doubt_friend(from, to, cause);
        self.invalidate_color_history(None);
    }

    pub fn on_turn_advance(&mut self, prev_turn1: u16, new_turn1: u16, stats_after: [Option<u16>; 5]) {
        self.consulted_steps_this_turn = 0;
        self.training_colors = [None; 5];
        self.tile_level_gains = [None; 5];
        let mut deterministic_step = false;
        self.doubt.with_her = false;
        if let Some(p) = self.pending_action.take().filter(|p| p.turn1 == prev_turn1 && new_turn1 == prev_turn1 + 1) {
            if !matches!(p.kind, PendingUafActionKind::ObservedRace | PendingUafActionKind::RegisteredRace
                | PendingUafActionKind::Outing { is_friend: None } | PendingUafActionKind::OutingWithSomeone) {
                self.non_race_turns |= 1u128 << (prev_turn1 - 1);
            }
            match p.kind {
                PendingUafActionKind::Train { slot, color, training_colors, level_gains, fail_rate, stat_before, friend_on_tile } => {
                    // Heat-Up charges decrement on every training execution, including failure.
                    for c in 0..3 {
                        self.buff_num[c] = self.buff_num[c].map(|n| n.saturating_sub(1));
                        self.heat_active[c] = self.buff_num[c].map(|n| n > 0);
                    }
                    self.last_turn_not_train = Some(false);
                    let succeeded = fail_rate == Some(0) || stat_before.zip(stats_after[usize::from(slot)])
                        .is_some_and(|(before, after)| after > before);
                    self.settle_friend_training(prev_turn1, friend_on_tile, succeeded);
                    if succeeded && let Some(col) = color {
                        let ci = col.index();
                        let mut any_unknown = training_colors.iter().any(Option::is_none);
                        for i in 0..5 {
                            if training_colors[i] == Some(col) {
                                if let (Some(g), Some(lv)) = (level_gains[i], self.sport_levels[ci * 5 + i]) {
                                    self.sport_levels[ci * 5 + i] = Some(lv.saturating_add(g).min(100));
                                    self.sport_level_last_turn[ci * 5 + i] = Some(new_turn1);
                                } else { any_unknown = true; }
                            }
                        }
                        if !any_unknown && !self.level_drift_dirty {
                            self.color_totals[ci] = self.exact_color_sum(ci);
                            deterministic_step = self.color_totals[ci].is_some();
                        }
                    }
                    if !deterministic_step {
                        self.invalidate_color_history(color);
                    }
                }
                PendingUafActionKind::Outing { is_friend: Some(true) } => {
                    (self.friend_stage, self.doubt.with_her) = (Some(2), true);
                    self.color_totals = std::array::from_fn(|c| self.total_after_outing(c));
                    for i in 0..15 {
                        if let Some(lv) = self.sport_levels[i] {
                            self.sport_levels[i] = Some(lv.saturating_add(1).min(100));
                            self.sport_level_last_turn[i] = Some(new_turn1);
                        }
                    }
                    if let Some(u) = self.friend_outings_used { self.friend_outings_used = Some(u.saturating_add(1).min(5)); }
                    self.last_turn_not_train = Some(true);
                    deterministic_step = true;
                }
                PendingUafActionKind::Outing { is_friend: None } | PendingUafActionKind::OutingWithSomeone => {
                    // Neither the participant nor the action that consumed this turn is known.
                    self.invalidate_unknown_turn(prev_turn1, new_turn1, FriendLostCause::CompanionUnread);
                    self.sport_levels = [None; 15];
                    self.sport_level_last_turn = [None; 15];
                }
                PendingUafActionKind::Rest | PendingUafActionKind::Infirmary
                | PendingUafActionKind::RegisteredRace | PendingUafActionKind::ObservedRace
                | PendingUafActionKind::Outing { is_friend: Some(false) } => {
                    self.last_turn_not_train = Some(true);
                    deterministic_step = true;
                }
            }
            self.recompute_heat_crossings();
        } else if new_turn1 > prev_turn1 {
            self.invalidate_unknown_turn(prev_turn1, new_turn1, FriendLostCause::TurnsNotSeen);
        }
        self.levels_proved &= deterministic_step;
        let exact_loss_allowed = new_turn1 == prev_turn1 + 1 && !self.level_drift_dirty && deterministic_step;
        for (n, &tt) in UAF_TOURNAMENT_TURNS_1BASED.iter().enumerate() {
            if prev_turn1 <= tt && tt < new_turn1 {
                let thr = UAF_TOURNAMENT_TARGETS[n];
                for c in 0..3 {
                    for s in 0..5 {
                        if self.win_history[n][c][s].is_none() && let Some(lv) = self.sport_levels[c * 5 + s] {
                            if lv >= thr { self.win_history[n][c][s] = Some(true); }
                            else if exact_loss_allowed { self.win_history[n][c][s] = Some(false); }
                        }
                    }
                }
            }
        }
        if UAF_CONSULT_RESET_TURNS_1BASED.iter().any(|&rt| prev_turn1 <= rt && rt < new_turn1) {
            self.consultations_remaining = Some(3);
        }
    }

    pub fn to_public_state(&self, input_rev: u64) -> UafTurnState {
        let color_totals = std::array::from_fn(|c| {
            self.color_totals[c].or_else(|| (!self.level_drift_dirty).then(|| self.exact_color_sum(c)).flatten())
        });
        UafTurnState {
            sport_levels: self.sport_levels,
            color_totals,
            consultations_remaining: self.consultations_remaining,
            training_colors: self.training_colors,
            heat_active: self.heat_active,
            input_rev,
        }
    }

    pub fn comp_color_wins(&self, turn1: u16) -> [Option<[u8; 3]>; 5] {
        let finished = uaf_completed_tournaments(turn1);
        std::array::from_fn(|n| {
            if n >= finished {
                return None;
            }
            let mut wins = [0u8; 3];
            for (c, slot) in wins.iter_mut().enumerate() {
                for res in self.win_history[n][c] {
                    if res? {
                        *slot += 1;
                    }
                }
            }
            Some(wins)
        })
    }

    pub fn build_input(
        &self,
        bundle: &crate::vision_career::VisionTurnBundle,
        rule_turn: uma_brain::RuleTurnInput,
        deck_slots: &[Option<ObservedDeckSlot>; 6],
        card_bonds: &crate::vision_career::PartnerBonds,
        zhong_ma_blue: Option<[i32; 5]>,
        card_db: Option<&uma_brain::CardDatabase>,
    ) -> UafTurnInput {
        let comp_color_wins = self.comp_color_wins(bundle.turn);
        let mut cards = [UafCardToken::default(); 6];
        let mut npcs = [UafNpcObservation::default(); 3];
        for (i, card) in cards.iter_mut().enumerate() {
            card.friendship = card_bonds[i].or_else(|| Self::starting_bond(deck_slots, i, card_db));
        }
        let friend = self.friend_state(deck_slots, card_bonds, &mut cards, card_db);
        // Off screen keep the last reading. On screen training_tiles replaces it
        // with this turn's bar, which could be obscured after the bond changed.
        if friend.kind == 0 {
            npcs[2].friendship = card_bonds[8];
        }
        let tiles = self.training_tiles(bundle, &mut cards, &mut npcs, deck_slots, card_db);
        for (npc, bond) in npcs[..2].iter_mut().zip(&card_bonds[6..8]) {
            // As with a card nobody has seen yet, this is the least the bond can be. 记者 comes on turn 13.
            npc.friendship = bond.or((npc.at_train == [false; 5]).then_some(0));
        }
        let locked_training_id = match bundle.restriction {
            Some(uma_brain::TrainingRestriction::Only(k)) if k < 5 => Some(k),
            _ => None,
        };
        let sport_level_age = std::array::from_fn(|i| {
            self.sport_level_last_turn[i].map_or(12, |lt| bundle.turn.saturating_sub(lt))
        });
        UafTurnInput {
            turn: bundle.turn, rule_turn, state: self.to_public_state(bundle.input_rev),
            consulted_steps: self.consulted_steps_this_turn,
            stats_disp: bundle.stats, caps_disp: bundle.caps, vital: bundle.lobby_vital,
            max_vital: bundle.max_vital, mood: bundle.mood, skill_pt: bundle.skill_pt,
            conditions_known: bundle.conditions.is_some(),
            failure_rate_bias: bundle.conditions.map_or(0, |c| c.failure_bias),
            is_ai_jiao: bundle.conditions.is_some_and(|c| c.charming),
            is_positive_thinking: bundle.conditions.is_some_and(|c| c.positive),
            zhong_ma_blue: zhong_ma_blue.map(|b| b.map(|v| v.clamp(0, 18) as i16)),
            sport_level_age, last_turn_not_train: self.last_turn_not_train, buff_num: self.buff_num,
            comp_color_wins, training_bonus: training_bonus(&comp_color_wins[..uaf_completed_tournaments(bundle.turn)]), tiles,
            locked_training_id, allowed_train_mask: bundle.target_mask,
            friend, npcs, cards, ..Default::default()
        }
    }
}
