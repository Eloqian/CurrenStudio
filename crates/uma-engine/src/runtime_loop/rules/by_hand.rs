//! The player buys the skills. 继续 after the stop counts as the visit.
use crate::ObservedControls;
use crate::runtime_parity::state::RuntimeController;
use crate::scenarios::{STOP_BEFORE_SKILLS, ScenarioContext, stop, tap, wait};
use uma_core::{ActionIntent, SceneId};

#[derive(Default)]
pub(crate) struct SkillStop {
    /// 继续 was pressed, and the page it was meant for has not been seen yet.
    answered: bool,
    /// The career whose evolutions the player has seen to.
    evolved: Option<String>,
}

impl SkillStop {
    pub(crate) fn answer(&mut self) {
        self.answered = true;
    }
}

impl RuntimeController {
    /// The player may have left the game in the shop, before it or behind it.
    pub(super) fn note_skills_by_hand(&mut self, ctx: &mut ScenarioContext<'_>, controls: &ObservedControls) {
        if !ctx.config.prep.stop_before_skills {
            return;
        }
        let game = ctx.game;
        match ctx.screen.scene {
            SceneId::CultivationLobby | SceneId::Training if self.skill_stop.answered => {
                let Some(turn) = game.valid_turn() else { return };
                self.vision_tracker.end_skill_visit(Some(turn));
                ctx.last_skill_visit = Some(turn);
                self.skill_stop.answered = false;
            }
            SceneId::SkillPurchase => {
                let policy = crate::vision_skill_shop::skill_policy_signature(ctx.config);
                if (controls.skill_open.is_some() || controls.career_completion.is_some())
                    && std::mem::take(&mut self.skill_stop.answered)
                {
                    self.router.mark_skills_finished_for(&game.identity, game.turn, true, policy);
                }
                ctx.skill_stop_answered = self.skill_stop.answered
                    || self.router.is_skills_finished_for(&game.identity, game.turn, true, policy);
            }
            SceneId::SkillEvolution => {
                if std::mem::take(&mut self.skill_stop.answered) {
                    self.skill_stop.evolved = Some(game.identity.run_id.clone());
                }
                ctx.skill_stop_answered = self.skill_stop.evolved.as_ref() == Some(&game.identity.run_id);
            }
            // The player went past the skills before 继续. The next career asks again.
            SceneId::FactorResult | SceneId::FactorConfirm | SceneId::PrepScenario | SceneId::PrepTrainee
            | SceneId::PrepLegacy | SceneId::PrepDeck | SceneId::PrepConfirm => self.skill_stop.answered = false,
            _ => {}
        }
    }
}

/// Skills in the cart are not bought yet, so the player is not done.
pub(super) fn leave_shop(ctx: &ScenarioContext<'_>, controls: &ObservedControls) -> Option<ActionIntent> {
    if !ctx.config.prep.stop_before_skills || ctx.screen.scene != SceneId::SkillPurchase {
        return None;
    }
    let Some(shop) = &controls.skill_shop else {
        // The question about the cart, then the notice of what was learned.
        let learned = controls.skill_acquired_close.filter(|_| ctx.skill_stop_answered);
        return match controls.skill_modal {
            Some(_) => Some(stop(STOP_BEFORE_SKILLS)),
            None => learned.map(|at| tap(at, "close acquired skills")),
        };
    };
    Some(if !ctx.skill_stop_answered || shop.confirm_tap.is_some() {
        stop(STOP_BEFORE_SKILLS)
    } else {
        shop.back_tap.map_or_else(|| wait("await skill shop back button"), |at| tap(at, "finish vision skill shop"))
    })
}
