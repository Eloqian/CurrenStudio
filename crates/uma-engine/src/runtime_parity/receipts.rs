mod daily;
mod lost_tap;
pub(crate) use lost_tap::{LostTaps, Watched};
use daily::shop_receipt;
mod transaction;
mod training;
pub(crate) use training::{TurnEvidence, sighted};
pub(crate) use transaction::{AlarmUse, ReconciledTx, Sighted};
use uma_core::SceneId;
use uma_vision::ScreenSnapshot;

pub(crate) fn parse_commit_training_key(action_key: &str) -> Option<(u16, u8)> {
    let rest = action_key.strip_prefix("turn-")?;
    let (turn_s, slot_s) = rest.split_once("-action-")?;
    let turn: u16 = turn_s.parse().ok()?;
    let slot: u8 = slot_s.parse().ok()?;
    ((1..=78).contains(&turn) && slot < 5).then_some((turn, slot))
}

pub(crate) fn matching_receipt_with_uaf(
    active_tx: &crate::ConsumableTx, daily_obs: Option<&crate::DailyObservation<'_>>,
    flow_input: &crate::FlowInput<'_>, controls: &crate::ObservedControls,
    game: &crate::CommittedSnapshot, screen: &ScreenSnapshot,
    evidence: Option<TurnEvidence>,
) -> Option<(ReconciledTx, String)> {
    use uma_core::ConsumableKind::*;
    let visual_scene = (screen.stable && screen.confidence > 0.0 && !matches!(screen.scene, SceneId::Unknown | SceneId::CareerPlayback))
        .then_some(screen.scene);
    let scene = visual_scene?;
    let daily_receipt = |tag: &str| {
        let d = daily_obs.filter(|d| d.stable && !d.downloading && d.scene == scene)?;
        let receipt = d.receipt?.trim();
        let value = receipt.strip_prefix(&format!("{tag}-{scene:?}-"))?;
        let key = &active_tx.action_key;
        match tag {
            "shop" => shop_receipt(key, value, d, controls).then_some(())?,
            "tp" => controls.tp_result_matches(key, value).then_some(())?,
            "recovery" | "parfait" => crate::arena_receipt_matches(key, value).then_some(())?,
            _ if value != "ok" => { value.parse::<u32>().ok()?; }
            _ => {}
        }
        Some(receipt.to_owned())
    };
    // Parse dated alarm keys once for both visual evidence and stock accounting.
    let receipt = ReconciledTx::for_receipt(active_tx, game, scene)?;
    if game.fresh && matches!(&evidence, Some(TurnEvidence::LostTap(key)) if *key == active_tx.action_key) {
        return Some((ReconciledTx::on_sight(active_tx, Sighted::NotApplied), format!("{}-not-applied", active_tx.action_key)));
    }
    let note = match active_tx.kind {
        CommitTraining => training::commit_receipt(active_tx, game, scene),
        UseStaminaItem if active_tx.action_key.starts_with("prep-tp-") => daily_receipt("tp"),
        UseStaminaItem => daily_receipt("recovery"),
        BuyShopItem => daily_receipt("shop"),
        UseGachaTicket => daily_receipt("gacha"),
        UseScenarioItem if active_tx.action_key.starts_with("daily-parfait-") => daily_receipt("parfait"),
        UseScenarioItem if active_tx.action_key.starts_with("uaf-consult-") => {
            let uaf_pre_swap = match evidence {
                Some(TurnEvidence::Consult(colors)) => Some(colors),
                _ => None,
            };
            crate::scenarios::uaf::match_consult_receipt(&active_tx.action_key, controls, game, screen, visual_scene, uaf_pre_swap)
        }
        UseScenarioItem => None,
        UseAlarmClock => {
            let key = &active_tx.action_key;
            let count_advanced = receipt.alarm.and_then(|used| used.before).zip(controls.alarm.used_in_run)
                .is_some_and(|(before, after)| after > before);
            let replay = scene == SceneId::RaceEntry
                && matches!(controls.paddock, Some(uma_vision::ObservedPaddock::PaddockView { .. }));
            if !game.fresh {
                None
            } else if scene == SceneId::CultivationLobby {
                // The game went back to its title and opened the career again. No page tells
                // whether the clock was taken, so it counts as used.
                Some(format!("{key}-reopened"))
            } else {
                (replay || count_advanced && matches!(scene, SceneId::AlarmPrompt | SceneId::RaceResult | SceneId::RaceEntry))
                    .then(|| format!("{key}-replayed"))
            }
        }
        RerollFactor => {
            if !game.fresh {
                return None;
            }
            // Only TP leave one. The last reroll removes the offer, and its pages carry no count,
            // only the way on to the comparison of every roll.
            let before = active_tx.action_key.strip_prefix("tp-reroll-")?.split('-').nth(1)?.parse::<u32>().ok()?;
            let settled = |f: &uma_vision::ObservedFactorScreen| f.reroll_remaining.is_some_and(|left| left < before)
                || before == 1 && f.reroll_tap.is_none()
                    && (f.continue_tap.is_some() || f.confirm_tap.is_some() && f.carousel_count.is_some_and(|n| n > 1));
            (scene == SceneId::FactorResult && controls.factor_screen.as_ref().is_some_and(settled))
                .then(|| format!("reroll-settled-{before}"))
        }
        PurchaseSkill if active_tx.action_key.starts_with("vision-skill-buy-") => {
            if !game.fresh {
                return None;
            }
            if matches!(&evidence, Some(TurnEvidence::UnpaidSkills(key)) if *key == active_tx.action_key) {
                return Some((ReconciledTx::on_sight(active_tx, Sighted::NotApplied), "vision-skill-buy-not-applied".into()));
            }
            let expected = crate::vision_skill_shop::expected_skill_sp(&active_tx.action_key)?;
            let observed = match &controls.skill_shop {
                Some(shop) if scene == SceneId::SkillPurchase && controls.skill_cart_empty => shop.skill_pt?,
                None if matches!(scene, SceneId::CultivationLobby | SceneId::Training) =>
                    controls.hud_turn.as_ref()?.skill_pt?,
                _ => return None,
            };
            (observed == expected).then(|| format!("vision-skill-buy-to-{observed}-{scene:?}"))
        }
        PurchaseSkill if active_tx.action_key.starts_with("evolve-") => {
            if !game.fresh || scene != SceneId::SkillEvolution {
                return None;
            }
            let key = active_tx.action_key.strip_prefix("evolve-")?;
            // Never substitute a stale purchased list for an unreadable modal.
            let ids = match &controls.skill_evolution {
                // One touch evolves all chosen skills. Their cards come one after another and
                // only the last one waits, so any of them proves the whole choice.
                Some(evo) if evo.is_reveal => {
                    let [id] = controls.evolved_skill_ids.as_slice() else { return None };
                    let chosen = key.split(',').any(|own| own.parse() == Ok(*id));
                    return (chosen && evo.confirm_tap.is_some())
                        .then(|| (receipt, format!("evolve-settled-{key}")));
                }
                Some(evo) if evo.is_complete_modal && !evo.is_confirm_modal && !evo.is_skip_confirm_modal =>
                    controls.evolved_skill_ids.clone(),
                Some(_) => return None,
                None => flow_input.skills.as_ref()?.purchased.iter().map(|&(id, _)| id).collect(),
            };
            let set: std::collections::BTreeSet<_> = ids.iter().copied().collect();
            if set.is_empty() || set.len() != ids.len()
                || crate::vision_skill_shop::evo_bind::evolution_key(&set) != active_tx.action_key
            {
                return None;
            }
            Some(format!("evolve-settled-{key}"))
        }
        _ => None,
    }?;
    Some((receipt, note))
}

#[cfg(test)]
#[path = "receipt_regressions.rs"]
mod regressions;

#[cfg(test)]
mod tests;
