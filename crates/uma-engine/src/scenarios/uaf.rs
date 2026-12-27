//! U.A.F. same-turn consultation controller, flow routing, and strict swap receipt matching.

use uma_brain::RuleAction;
use uma_core::{
    ActionIntent, ConsumableKind, SceneId, UafAction, UafConsultationKind, UafSportColor,
    UafTurnState,
};
use uma_vision::{
    ScreenSnapshot, UAF_SUBPAGE_CONCERT_PROMPT, UAF_SUBPAGE_TOURNAMENT_CUTIN, UAF_SUBPAGE_HEAT_CUTIN, UAF_SUBPAGE_TOURNAMENT_OPEN, UAF_SUBPAGE_TOURNAMENT_RESULT,
    UafConsultationObservation, UafLobbyObservation, UafSportOverviewObservation,
    UafTournamentResultObservation, UafTrainingObservation,
};

use super::{ScenarioContext, career_actions, navigate, spend, tap, wait};
use crate::flow::Point;
use crate::{CommittedSnapshot, ObservedControls};

pub const UAF_MAX_CONSULT_STEPS_PER_TURN: u8 = 2;
pub(crate) const PICK_FRIEND: &str = "select uaf outing companion";
pub(crate) const PICK_GUEST: &str = "select uaf outing guest";
pub(crate) const PICK_TRAINEE: &str = "select uaf outing trainee";

/// Friend and group cards in the deck besides 都留岐凉花.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UafGuests {
    #[default]
    None,
    Friends,
    WithGroup,
}

pub(crate) fn select_outing(ctx: &ScenarioContext<'_>) -> ActionIntent {
    // The shared picker exposes active rows and the preferred target separately.
    // A group submenu or several companion rows cannot identify one friend.
    let rows = &ctx.outing;
    if ctx.uaf_guests != UafGuests::None && !rows.is_team_submenu {
        // The search counts on 都留岐凉花 or on going alone. One other friend is as good as
        // that. A group opens a second list that cannot be read.
        let mut others = rows.buttons.iter().map(|&(_, p)| p).filter(|&p| Some(p) != rows.trainee_tap);
        let guest = others.next().filter(|_| others.next().is_none() && ctx.uaf_guests == UafGuests::Friends);
        if let Some((target, reason)) = rows.friend_tap.map(|p| (p, PICK_FRIEND))
            .or(guest.map(|p| (p, PICK_GUEST))).or(rows.trainee_tap.map(|p| (p, PICK_TRAINEE)))
        {
            return tap(target, reason);
        }
    } else if let Some(target) = ctx.flow_input.continue_button
        && !rows.is_team_submenu
        && rows.buttons.iter().filter(|(_, p)| *p == target).count() == 1
    {
        match (rows.group_entry_tap == Some(target), rows.trainee_tap == Some(target)) {
            (false, true) => return tap(target, PICK_TRAINEE),
            (true, false) if rows.buttons.iter().all(|&(_, p)| {
                p == target || Some(p) == rows.trainee_tap
            }) => return tap(target, PICK_FRIEND),
            _ => {}
        }
    }
    wait("await identified uaf outing participant")
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct UafObservation {
    pub lobby: Option<UafLobbyObservation>,
    pub training: Option<UafTrainingObservation>,
    pub consultation: Option<UafConsultationObservation>,
    pub overview: Option<UafSportOverviewObservation>,
    pub tournament_result: Option<UafTournamentResultObservation>,
    pub race_rank_visible: bool,
    pub tournament_open: Option<Point>,
    pub concert_skip: Option<Point>,
    pub tournament_skip: Option<Point>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingConsultStep {
    pub run_id: String,
    pub turn1: u16,
    pub origin_rem: u8,
    pub from: UafSportColor,
    pub to: UafSportColor,
    pub pre_swap_colors: [UafSportColor; 5],
    pub dispatched: bool,
    pub action_key: String,
}

impl PendingConsultStep {
    pub fn format_key(
        run_id: &str, turn1: u16, origin_rem: u8, from: UafSportColor, to: UafSportColor,
        pre: [UafSportColor; 5],
    ) -> String {
        let board: String = pre.into_iter().map(color_code).collect();
        format!("uaf-consult-{run_id}-t{turn1}-rem{origin_rem}-{}-to-{}-pre-{board}", from.slug(), to.slug())
    }
}

fn color_code(color: UafSportColor) -> char {
    match color {
        UafSportColor::Blue => 'b',
        UafSportColor::Red => 'r',
        UafSportColor::Yellow => 'y',
    }
}

type ConsultKey = (String, u16, u8, UafSportColor, UafSportColor, [UafSportColor; 5]);

/// Only the part after the last pair is certain not to belong to the name of the run.
pub fn parse_uaf_consult_key(key: &str) -> Option<ConsultKey> {
    let body = key.strip_prefix("uaf-consult-")?;
    let (before_to, tail) = body.rsplit_once("-to-")?;
    let (to_s, codes) = tail.split_once("-pre-")?;
    let codes: [u8; 5] = codes.as_bytes().try_into().ok()?;
    let [a, b, c, d, e] = codes.map(|code| {
        UafSportColor::ALL.into_iter().find(|&col| color_code(col) == char::from(code))
    });
    let pre = [a?, b?, c?, d?, e?];
    let to = UafSportColor::from_slug(to_s)?;
    let (before_from, from_s) = before_to.rsplit_once('-')?;
    let from = UafSportColor::from_slug(from_s)?;
    let (before_rem, rem_s) = before_from.rsplit_once("-rem")?;
    let origin_rem: u8 = rem_s.parse().ok()?;
    let (run_id, turn_s) = before_rem.rsplit_once("-t")?;
    let turn1: u16 = turn_s.parse().ok()?;
    (!run_id.is_empty() && (1..=78).contains(&turn1) && origin_rem >= 1 && from != to)
        .then(|| (run_id.to_owned(), turn1, origin_rem, from, to, pre))
}

fn apply_swap(colors: [UafSportColor; 5], from: UafSportColor, to: UafSportColor) -> [UafSportColor; 5] {
    colors.map(|c| if c == from { to } else { c })
}

fn contradicts(board: [Option<UafSportColor>; 5], cards: [UafSportColor; 5]) -> bool {
    board.into_iter().zip(cards).any(|(seen, card)| seen.is_some_and(|c| c != card))
}

impl UafObservation {
    /// The count and the board after the swap `action_key` names.
    pub(crate) fn consultation_result(&self, action_key: &str) -> Option<(Option<u8>, [UafSportColor; 5])> {
        let (rem, colors) = match (&self.training, &self.consultation, &self.lobby) {
            (Some(t), None, _) => (t.consultations_remaining, t.training_colors),
            (None, Some(c), _) if c.modal_visible && !c.is_confirm_submodal => {
                (c.remaining, c.current_board)
            }
            // A swap opened from the lobby returns there. No colours are shown, but
            // the count only goes down once the swap is made.
            (None, None, Some(l)) => {
                let (.., from, to, pre) = parse_uaf_consult_key(action_key)?;
                return Some((Some(l.consultations_remaining?), apply_swap(pre, from, to)));
            }
            _ => return None,
        };
        let [a, b, c, d, e] = colors;
        Some((rem, [a?, b?, c?, d?, e?]))
    }
}

/// Only the consultation can deal this board, so the cards prove it. The count on record can have
/// been misread before the swap. In the lobby, which shows no cards, the count is the proof.
pub(crate) fn match_consult_receipt(
    action_key: &str,
    controls: &ObservedControls,
    game: &CommittedSnapshot,
    screen: &ScreenSnapshot,
    visual_scene: Option<SceneId>,
    pre_swap: Option<[UafSportColor; 5]>,
) -> Option<String> {
    if !game.fresh || !screen.stable {
        return None;
    }
    let scene = visual_scene?;
    let (run_id, turn1, origin_rem, from, to, pre) = parse_uaf_consult_key(action_key)?;
    if run_id != game.identity.run_id || turn1 != game.turn {
        return None;
    }
    let label = match scene {
        SceneId::Training if controls.uaf.training.is_some() => "settled",
        SceneId::UafConsultation if controls.uaf.consultation.is_some() => "inmodal",
        SceneId::CultivationLobby if controls.uaf.lobby.is_some() => "lobby",
        _ => return None,
    };
    let (rem, colors) = controls.uaf.consultation_result(action_key)?;
    if pre_swap.is_some_and(|live| live != pre) {
        return None;
    }
    ((scene != SceneId::CultivationLobby || rem == Some(origin_rem - 1)) && pre.contains(&from) && colors == apply_swap(pre, from, to))
        .then(|| format!("uaf-consult-{label}-{origin_rem}-{}-to-{}", from.slug(), to.slug()))
}

#[derive(Debug, Default)]
pub struct VisionUafConsultController {
    pub active: Option<PendingConsultStep>,
    pub queued: Vec<(UafSportColor, UafSportColor)>,
    choice: Option<(u64, ActionIntent, &'static str)>,
    promise: Option<promise::Promise>,
}

impl VisionUafConsultController {
    pub(crate) fn clear_uncommitted(&mut self) {
        self.queued.clear();
        self.promise = None;
        if self.active.as_ref().is_some_and(|step| !step.dispatched) {
            self.active = None;
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn has_pending(&self) -> bool {
        self.active.is_some() || !self.queued.is_empty()
    }

    pub fn pre_swap_colors(&self) -> Option<[UafSportColor; 5]> {
        self.active.as_ref().map(|s| s.pre_swap_colors)
    }

    pub fn plan_consultation(
        &mut self,
        run_id: &str,
        turn1: u16,
        kind: UafConsultationKind,
        rem: u8,
        colors: [UafSportColor; 5],
        made: u8,
    ) -> bool {
        let steps = kind.atomic_steps();
        if steps.is_empty()
            || rem < kind.cost()
            || made.saturating_add(steps.len() as u8) > UAF_MAX_CONSULT_STEPS_PER_TURN
        {
            return false;
        }
        let mut sim = colors;
        for &(from, to) in steps {
            if from == to || !sim.contains(&from) {
                return false;
            }
            sim = apply_swap(sim, from, to);
        }
        let (first_from, first_to) = steps[0];
        self.active = Some(PendingConsultStep {
            run_id: run_id.to_owned(),
            turn1,
            origin_rem: rem,
            from: first_from,
            to: first_to,
            pre_swap_colors: colors,
            dispatched: false,
            action_key: PendingConsultStep::format_key(run_id, turn1, rem, first_from, first_to, colors),
        });
        self.queued = steps[1..].to_vec();
        true
    }

    pub fn note_dispatched(&mut self, action_key: &str) {
        if let Some(step) = &mut self.active
            && step.action_key == action_key
        {
            step.dispatched = true;
        }
    }

    pub fn revert_unsent(&mut self, action_key: &str) {
        if let Some(step) = &mut self.active
            && step.action_key == action_key
        {
            step.dispatched = false;
        }
    }

    pub fn on_reconciled(
        &mut self,
        action_key: &str,
        observed_rem: Option<u8>,
        observed_colors: Option<[UafSportColor; 5]>,
    ) {
        let (Some(next_rem), Some(next_colors)) = (observed_rem, observed_colors) else { return };
        let Some(prev) = self.active.as_ref().filter(|s| s.action_key == action_key) else { return };
        let turn1 = prev.turn1;
        let run_id = prev.run_id.clone();
        self.active = None;
        if let Some((from, to)) = (!self.queued.is_empty()).then(|| self.queued.remove(0))
            && next_rem > 0
            && next_colors.contains(&from)
        {
            self.active = Some(PendingConsultStep {
                action_key: PendingConsultStep::format_key(&run_id, turn1, next_rem, from, to, next_colors),
                run_id,
                turn1,
                origin_rem: next_rem,
                from,
                to,
                pre_swap_colors: next_colors,
                dispatched: false,
            });
        } else {
            self.queued.clear();
        }
    }

    /// The page shows other cards than those the next swap was chosen for.
    pub(crate) fn contradicted_by(&self, page: &UafConsultationObservation) -> bool {
        self.active.as_ref().is_some_and(|step| !step.dispatched && page.modal_visible
            && (contradicts(page.current_board, step.pre_swap_colors) || page.is_confirm_submodal
                && contradicts(page.after_board, apply_swap(step.pre_swap_colors, step.from, step.to))))
    }

    fn decide_modal(&mut self, ctx: &ScenarioContext<'_>, run_id: &str, turn1: u16) -> ActionIntent {
        if ctx.awaiting_receipt {
            // An open confirmation looks the same whether its tap was lost or is
            // still playing. The page behind it shows whether the swap happened.
            let open = ctx.uaf.consultation.as_ref()
                .filter(|c| ctx.receipt_resumed && c.modal_visible && c.is_confirm_submodal);
            return open.and_then(|c| c.cancel_button).map_or_else(
                || wait("await uaf consultation receipt"),
                |p| tap(p, "close the dialog to settle the last swap"),
            );
        }
        let Some(cm) = ctx.uaf.consultation.as_ref().filter(|c| c.modal_visible) else {
            return wait("await uaf consultation page");
        };
        let Some(step) = self.active.as_ref().filter(|s| s.run_id == run_id && s.turn1 == turn1) else {
            return navigate(cm.cancel_button, "unowned uaf consultation confirmation");
        };
        if step.dispatched {
            return wait("await uaf consultation receipt");
        }
        // The cards are the proof. A swap changes them in any case, so the counts need not agree as well.
        if self.contradicted_by(cm) {
            return navigate(cm.cancel_button, "uaf consultation board mismatch");
        }
        let expected = apply_swap(step.pre_swap_colors, step.from, step.to);
        if cm.current_board.contains(&None) {
            return wait("await current uaf board");
        }
        if !cm.is_confirm_submodal && (cm.no_selection || contradicts(cm.after_board, expected)) {
            let pair = cm.pair_buttons.iter().find(|&&(f, t, _)| (f, t) == (step.from, step.to));
            return navigate(pair.map(|p| p.2), "select uaf consultation pair");
        }
        if cm.after_board.contains(&None) {
            return wait("await uaf consultation preview");
        }
        if !cm.is_confirm_submodal {
            return navigate(cm.execute_button, "open uaf consultation confirm");
        }
        cm.confirm_button.map_or_else(
            || wait("await uaf consultation confirm button"),
            |p| spend(p, ConsumableKind::UseScenarioItem, step.action_key.clone()),
        )
    }

    pub fn decide(&mut self, ctx: &ScenarioContext<'_>, state: Option<&UafTurnState>) -> ActionIntent {
        let run_id = ctx.game.identity.run_id.as_str();
        let turn1 = ctx.game.turn;
        if self.active.as_ref().is_some_and(|step| step.run_id != run_id || step.turn1 != turn1) {
            self.reset();
        }

        if ctx.screen.scene == SceneId::SystemModal {
            return match ctx.scene_subpage {
                Some(UAF_SUBPAGE_TOURNAMENT_OPEN) => {
                    navigate(ctx.uaf.tournament_open, "open uaf tournament")
                }
                Some(UAF_SUBPAGE_CONCERT_PROMPT) => {
                    navigate(ctx.uaf.concert_skip, "skip uaf concert prompt")
                }
                Some(UAF_SUBPAGE_TOURNAMENT_CUTIN) => {
                    navigate(ctx.uaf.tournament_skip, "skip uaf tournament cut-in")
                }
                // The effect starts by itself, so any button that leads on will do.
                Some(UAF_SUBPAGE_HEAT_CUTIN) => navigate(
                    ctx.flow_input.continue_button.or(ctx.flow_input.dismiss_notice), "dismiss uaf heat cut-in",
                ),
                _ => navigate(ctx.flow_input.dismiss_notice, "dismiss notice"),
            };
        }
        if ctx.screen.scene == SceneId::RaceResult && ctx.scene_subpage == Some(UAF_SUBPAGE_TOURNAMENT_RESULT) {
            return navigate(
                ctx.uaf.tournament_result.as_ref().and_then(|r| r.advance_button),
                "advance uaf tournament result",
            );
        }
        if ctx.screen.scene == SceneId::UafSportOverview {
            return navigate(
                ctx.uaf.overview.as_ref().and_then(|o| o.close_button),
                "close uaf sport overview",
            );
        }
        if ctx.screen.scene == SceneId::UafConsultation {
            return self.decide_modal(ctx, run_id, turn1);
        }
        if ctx.screen.scene == SceneId::Outing {
            return select_outing(ctx);
        }
        if !matches!(ctx.screen.scene, SceneId::CultivationLobby | SceneId::Training) {
            return wait("await recognized uaf scene");
        }
        if ctx.awaiting_receipt {
            return wait("await consumable receipt");
        }
        if ctx.screen.scene == SceneId::CultivationLobby
            && let Some(open_btn) = ctx.uaf.lobby.as_ref().and_then(|l| l.tournament_open_button).or(ctx.uaf.tournament_open)
            && uma_core::UAF_TOURNAMENT_TURNS_1BASED.contains(&turn1)
        {
            return tap(open_btn, "open uaf tournament");
        }
        let consult_btn = match ctx.screen.scene {
            SceneId::Training => ctx.uaf.training.as_ref().and_then(|t| t.consultation_button),
            SceneId::CultivationLobby => ctx.uaf.lobby.as_ref().and_then(|l| l.consultation_button),
            _ => None,
        };
        if self.active.is_some() {
            return navigate(consult_btn, "open uaf consultation modal");
        }
        self.turn_choice(ctx, state, consult_btn)
    }
}

mod choice;
mod promise;

#[cfg(test)]
#[path = "../../tests/p1c/uaf.rs"]
mod p1c;
#[cfg(test)]
mod handoff_tests;
#[cfg(test)]
mod outing_tests;
