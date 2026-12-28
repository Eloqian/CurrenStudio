//! The optional evolutions of the scenario, ticked one after another before 确定.
use super::{Point, SkillListObservation, tap, wait};
use crate::vision_skill_shop::evo_bind::of_scenario;
use std::collections::{BTreeMap, BTreeSet};
use uma_core::ActionIntent;

/// Recorded pages answer a touch within half a second.
const ANSWER_MS: u64 = 2_000;
const TRIES: u8 = 3;

pub(super) struct Ticks {
    since_ms: u64,
    /// Seen with a tick, or counted by the page.
    pub(super) ticked: BTreeSet<u32>,
    tries: BTreeMap<u32, u8>,
    asked: Option<Asked>,
}

struct Asked {
    id: u32,
    intent: ActionIntent,
    left: Option<u8>,
    ms: u64,
    dispatched: bool,
}

impl Ticks {
    pub(super) fn start(now_ms: u64) -> Self {
        Self { since_ms: now_ms, ticked: BTreeSet::new(), tries: BTreeMap::new(), asked: None }
    }

    pub(super) fn note_dispatched(&mut self, intent: &ActionIntent) {
        if let Some(asked) = self.asked.as_mut().filter(|asked| asked.intent == *intent) {
            asked.dispatched = true;
            *self.tries.entry(asked.id).or_default() += 1;
        }
    }

    /// The summary proves a tick that the page did not show, whoever made it.
    pub(super) fn named_in(&mut self, summary: &BTreeSet<u32>) -> &BTreeSet<u32> {
        self.ticked.extend(summary.iter().filter(|&&id| of_scenario(id)));
        &self.ticked
    }

    /// A tick that cannot be made never holds up the end of the career.
    pub(super) fn decide(&mut self, list: &SkillListObservation, go_on: Point, now_ms: u64) -> ActionIntent {
        self.ticked.extend(list.scenario_options.iter().filter(|o| o.checked).map(|o| o.id));
        if let Some(asked) = self.asked.take_if(|asked| asked.dispatched) {
            let left = asked.left.zip(list.scenario_left);
            if left.is_some_and(|(before, now)| now < before) {
                self.ticked.insert(asked.id);
            } else if !self.ticked.contains(&asked.id) {
                if now_ms.saturating_sub(asked.ms) < ANSWER_MS {
                    self.asked = Some(asked);
                    return wait("await the tick of a scenario evolution");
                }
                // Touched again only when the page proves that nothing was ticked. It would undo a tick.
                if left.is_none() {
                    self.tries.insert(asked.id, TRIES);
                }
            }
        }
        let undrawn = list.scenario_options.is_empty() && list.scenario_left.is_some_and(|left| left > 0);
        if (list.scenario_unread || undrawn) && now_ms.saturating_sub(self.since_ms) < ANSWER_MS {
            return wait("await the scenario evolutions");
        }
        let next = list.scenario_options.iter().filter(|_| list.scenario_left != Some(0)).find(|o| {
            o.wanted && !self.ticked.contains(&o.id) && self.tries.get(&o.id).is_none_or(|&n| n < TRIES)
        });
        let Some(option) = next else {
            return tap(go_on, if self.ticked.is_empty() { "go on without a scenario evolution" } else { "go on with the scenario evolutions" });
        };
        let intent = tap(option.target, "select a scenario evolution");
        self.asked = Some(Asked { id: option.id, intent: intent.clone(), left: list.scenario_left, ms: now_ms, dispatched: false });
        intent
    }
}

#[cfg(test)]
mod tests {
    use super::super::ScenarioOption;
    use crate::runtime_tests::{proposal, screen};
    use crate::scenarios::{ScenarioContext, ScenarioRouter};
    use crate::{StateCommitter, Watchdog};
    use std::collections::BTreeSet;
    use uma_core::{ActionIntent, AppConfig, SceneId, StateSource};

    const GO_ON: (i32, i32) = (518, 1184);
    const BACK: (i32, i32) = (201, 1183);
    const OWN: u32 = 102_501_211;
    const FIRST: u32 = 407_031;
    const SECOND: u32 = 407_011;

    struct Game {
        committed: crate::CommittedSnapshot,
        router: ScenarioRouter,
        cfg: AppConfig,
    }

    impl Game {
        fn new() -> Self {
            let mut committer = StateCommitter::new("test", StateSource::Vision);
            Self {
                committed: committer.commit(proposal("evo")).unwrap(),
                router: ScenarioRouter::new(Default::default(), Watchdog::new(60_000, 120_000, 240_000, 0)),
                cfg: AppConfig::default(),
            }
        }

        /// Where the tap goes, or the reason to wait.
        fn see(&mut self, ms: u64, scene: SceneId, fill: impl FnOnce(&mut ScenarioContext<'_>)) -> Result<(i32, i32), String> {
            let screen = screen(scene);
            let mut ctx = ScenarioContext::new(&self.committed, &screen, &self.cfg, ms);
            fill(&mut ctx);
            match self.router.decide(&ctx).intent {
                ActionIntent::Tap { x, y, .. } => Ok((x, y)),
                ActionIntent::ConsumableTap { action_key, .. } => Err(action_key),
                ActionIntent::Wait { reason, .. } => Err(reason),
                other => panic!("{other:?}"),
            }
        }

        fn career_end(&mut self, ms: u64) {
            let _ = self.see(ms, SceneId::SkillPurchase, |_| {});
        }

        /// The page with both evolutions, as in the picture of 28 December.
        fn page(&mut self, ms: u64, left: Option<u8>, ticks: [bool; 2]) -> Result<(i32, i32), String> {
            self.see(ms, SceneId::SkillEvolution, |ctx| {
                (ctx.skill_list.evolution_go_on, ctx.skill_list.evolution_back) = (Some(GO_ON), Some(BACK));
                ctx.skill_list.scenario_left = left;
                ctx.skill_list.scenario_options = [(FIRST, 321), (SECOND, 741)].into_iter().zip(ticks)
                    .map(|((id, y), checked)| ScenarioOption { id, checked, wanted: true, target: (62, y) }).collect();
            })
        }

        fn summary(&mut self, ms: u64, ids: &[u32]) -> Result<(i32, i32), String> {
            let ids: BTreeSet<u32> = ids.iter().copied().collect();
            self.see(ms, SceneId::SkillEvolution, |ctx| {
                ctx.skill_list.evolution_confirm = Some((ids, (519, 1183)));
                ctx.skill_list.evolution_back = Some(BACK);
            })
        }
    }

    #[test]
    fn both_evolutions_are_ticked_and_confirmed() {
        let mut game = Game::new();
        game.career_end(0);
        assert_eq!(game.page(1_000, Some(2), [false; 2]), Ok((62, 321)));
        assert!(game.page(1_300, Some(2), [false; 2]).unwrap_err().contains("await the tick"));
        // Once the green box shows the tick, once only the number of the page does.
        assert_eq!(game.page(1_600, Some(1), [true, false]), Ok((62, 741)));
        assert_eq!(game.page(2_200, Some(0), [true, false]), Ok(GO_ON));
        assert_eq!(game.summary(3_500, &[FIRST, SECOND]), Err(format!("evolve-{SECOND},{FIRST}")));
    }

    #[test]
    fn a_touch_is_repeated_only_when_the_page_proves_it_was_lost() {
        let mut game = Game::new();
        game.career_end(0);
        for ms in [1_000, 3_500, 6_000] {
            assert_eq!(game.page(ms, Some(2), [false, true]), Ok((62, 321)), "{ms}");
        }
        // Three lost touches are enough. The end of the career does not wait for them.
        assert_eq!(game.page(8_500, Some(2), [false, true]), Ok(GO_ON));
        // Without the number a second touch could take the tick away again.
        let mut game = Game::new();
        game.career_end(0);
        assert_eq!(game.page(1_000, None, [false, true]), Ok((62, 321)));
        assert_eq!(game.page(3_500, None, [false, true]), Ok(GO_ON));
    }

    #[test]
    fn a_summary_with_nothing_ticked_is_confirmed_too() {
        let mut game = Game::new();
        game.career_end(0);
        assert_eq!(game.see(1_000, SceneId::SkillEvolution, |ctx| {
            (ctx.skill_list.evolution_go_on, ctx.skill_list.evolution_back) = (Some(GO_ON), Some(BACK));
        }), Ok(GO_ON));
        assert_eq!(game.summary(3_000, &[]), Ok((519, 1183)));
    }

    #[test]
    fn a_summary_names_only_what_was_chosen() {
        let mut game = Game::new();
        // The trainee's own choice first, then one of the scenario.
        game.career_end(0);
        assert_eq!(game.see(1_000, SceneId::SkillEvolution, |ctx| {
            ctx.skill_list.evolution_rows = vec![(OWN, 4, (0, None), (64, 400))];
            ctx.skill_list.evolution = [OWN].into();
            ctx.skill_list.evolution_checked = [OWN].into();
            ctx.skill_list.evolution_list_confirm = Some((520, 1180));
        }), Ok((520, 1180)));
        assert_eq!(game.page(2_500, Some(1), [true, false]), Ok((62, 741)));
        assert_eq!(game.page(3_000, Some(0), [true, true]), Ok(GO_ON));
        assert!(game.summary(4_500, &[OWN, OWN + 1]).unwrap_err().contains("await matching"));
        // Cards below the edge of the list are not read. They evolve all the same.
        assert_eq!(game.summary(5_000, &[OWN]), Err(format!("evolve-{SECOND},{FIRST},{OWN}")));

        // After a restart nobody remembers the ticks. The page behind shows them.
        let mut game = Game::new();
        game.career_end(0);
        assert_eq!(game.summary(1_000, &[FIRST]), Ok(BACK));
        assert_eq!(game.page(3_000, Some(0), [true, false]), Ok(GO_ON));
        assert_eq!(game.summary(4_500, &[FIRST]), Err(format!("evolve-{FIRST}")));
    }

    #[test]
    fn a_choice_made_by_hand_leads_back_to_the_choice() {
        let mut game = Game::new();
        game.career_end(0);
        assert_eq!(game.page(1_000, Some(0), [true, true]), Ok(GO_ON));
        assert_eq!(game.summary(2_500, &[OWN, FIRST, SECOND]), Ok(BACK));
        // One page further back lies the choice. Going on from here would come to the same summary.
        assert_eq!(game.page(4_000, Some(0), [true, true]), Ok(BACK));
    }

    #[test]
    fn the_summary_proves_a_tick_the_page_did_not_show() {
        let mut game = Game::new();
        game.career_end(0);
        assert_eq!(game.page(1_000, None, [false, true]), Ok((62, 321)));
        assert_eq!(game.page(3_500, None, [false, true]), Ok(GO_ON));
        assert_eq!(game.summary(5_000, &[FIRST, SECOND]), Err(format!("evolve-{SECOND},{FIRST}")));

        // Ticked by the player, and the page cannot be read.
        let mut game = Game::new();
        game.career_end(0);
        assert_eq!(game.page(1_000, Some(0), [false, false]), Ok(GO_ON));
        assert_eq!(game.summary(2_500, &[FIRST]), Err(format!("evolve-{FIRST}")));
    }

    #[test]
    fn cards_still_to_be_drawn_are_waited_for() {
        let mut game = Game::new();
        game.career_end(0);
        let empty = |ctx: &mut ScenarioContext<'_>| {
            (ctx.skill_list.evolution_go_on, ctx.skill_list.evolution_back) = (Some(GO_ON), Some(BACK));
            ctx.skill_list.scenario_left = Some(2);
        };
        assert!(game.see(1_000, SceneId::SkillEvolution, empty).unwrap_err().contains("await the scenario"));
        assert_eq!(game.see(3_100, SceneId::SkillEvolution, empty), Ok(GO_ON));
    }
}
