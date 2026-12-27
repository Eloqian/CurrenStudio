use crate::{CommittedSnapshot, ConsumableTx};
use uma_core::{ConsumableKind, SceneId};

pub(crate) enum TurnEvidence {
    Consult([uma_core::UafSportColor; 5]),
    /// Key of a skill payment whose touch was lost.
    UnpaidSkills(String),
    /// Key of a free reroll, an alarm or a drink whose touch was lost.
    LostTap(String),
}

pub(crate) fn commit_receipt(tx: &ConsumableTx, game: &CommittedSnapshot, scene: SceneId) -> Option<String> {
    if !game.fresh { return None; }
    let (origin_turn, _) = super::parse_commit_training_key(&tx.action_key)?;
    if game.valid_turn().is_some_and(|t| t > origin_turn)
        && matches!(
            scene,
            SceneId::CultivationLobby | SceneId::Training | SceneId::RaceEntry
        )
    {
        Some(format!("turn-advanced-{origin_turn}-to-{}", game.turn))
    } else if origin_turn == game.max_turn
        && matches!(
            scene,
            SceneId::FactorResult
                | SceneId::FactorConfirm
                | SceneId::SkillPurchase
                | SceneId::SkillEvolution
        )
    {
        Some(format!("final-turn-settled-{origin_turn}-{scene:?}"))
    } else {
        None
    }
}

/// Where a restarted session finds the game decides a pending training or swap.
/// Nothing is tapped again from memory, so only the page that could still be
/// playing the old tap has to show a changed date or a readable count first.
pub(crate) fn sighted(
    tx: &ConsumableTx, controls: &crate::ObservedControls, scene: SceneId,
) -> Option<super::Sighted> {
    use super::Sighted::*;
    use SceneId::*;
    if !tx.settles_on_sight() || matches!(scene, Unknown | StartupLogo | TitleStart | CareerPlayback
        | SystemModal | ConnectionError | DownloadPrompt)
    {
        return None;
    }
    let swap = crate::scenarios::uaf::parse_uaf_consult_key(&tx.action_key);
    let origin = super::parse_commit_training_key(&tx.action_key).map(|(turn, _)| turn)
        .or(swap.as_ref().map(|key| key.1))?;
    let date = controls.hud_turn.as_ref().and_then(|h| h.turn);
    let turn_over = date.is_some_and(|t| t != origin);
    if tx.kind == ConsumableKind::CommitTraining {
        return match scene {
            CultivationLobby if date == Some(origin) => Some(NotApplied),
            CultivationLobby if date.is_none() => None,
            Training if !turn_over => None,
            _ => Some(TurnOver),
        };
    }
    let remaining = match scene {
        CultivationLobby => controls.uaf.lobby.as_ref().and_then(|l| l.consultations_remaining),
        Training => controls.uaf.training.as_ref().and_then(|t| t.consultations_remaining),
        // The game leaves this page by itself once a swap goes through.
        UafConsultation => {
            let page = controls.uaf.consultation.as_ref().filter(|c| !c.is_confirm_submodal)?;
            let dealt = swap.as_ref()?.5;
            let unchanged = page.current_board.iter().zip(dealt).all(|(now, was)| *now == Some(was));
            page.remaining.or_else(|| unchanged.then_some(swap.as_ref()?.2))
        }
        _ => return Some(TurnOver),
    };
    let before = swap?.2;
    match remaining {
        _ if turn_over => Some(TurnOver),
        Some(n) if n == before => Some(NotApplied),
        Some(n) if n < before => Some(TurnOver),
        _ => None,
    }
}
