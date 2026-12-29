//! Assign a new committer run on career, source or verified rewind boundaries.
use super::{ScenarioKind, SceneId, SourceEpoch, VisionCareerTracker, is_prep};

impl VisionCareerTracker {
    pub fn resolve_run_id(
        &mut self,
        epoch: SourceEpoch,
        scenario: ScenarioKind,
        scene: SceneId,
        hud_turn: Option<u16>,
    ) -> String {
        let prep = is_prep(scene);
        let entering_prep = prep
            && !is_prep(self.last_scene)
            && (self.run_completed || self.last_turn > 0 || !self.prep_seen);
        let context_changed = self
            .active_run
            .as_ref()
            .is_some_and(|(e, s, _)| *e != epoch || *s != scenario);
        let mut turn_rewound = false;
        if !entering_prep
            && !context_changed
            && let Some((_, _, cur_id)) = &self.active_run
            && let Some(t) = hud_turn.filter(|&t| t > 0 && self.last_turn > t)
        {
            let next = match self.rewind_streak {
                Some((prev, n)) if prev == t => n.saturating_add(1),
                _ => 1,
            };
            if next < 2 {
                self.rewind_streak = Some((t, next));
                self.last_scene = scene;
                return cur_id.clone();
            }
            self.rewind_streak = None;
            turn_rewound = true;
        } else {
            if entering_prep
                || context_changed
                || self.active_run.is_none()
                || hud_turn.is_some_and(|t| t >= self.last_turn)
            {
                self.rewind_streak = None;
            }
        }
        self.prep_seen |= prep;
        if context_changed || turn_rewound {
            self.trace.transition(if context_changed { "context_changed" } else { "turn_rewound" }, self.last_turn, hud_turn);
            self.discard_checkpoint();
        } else if prep {
            // One picture can be taken for a setup page. The next turn page tells whether the
            // career goes on.
            if entering_prep {
                self.trace_event("preparation");
            }
            self.set_record_aside("preparation");
        }
        if self.active_run.is_none() || entering_prep || turn_rewound || context_changed {
            let next_id = crate::committer::new_vision_run_id(epoch);
            let from_t1 = (self.prep_seen || self.active_run.is_none()) && hud_turn == Some(1);
            self.trace.new_run();
            *self = Self {
                checkpoint: self.checkpoint.take(),
                trace: std::mem::take(&mut self.trace),
                active_run: Some((epoch, scenario, next_id.clone())),
                last_scene: scene,
                last_turn: hud_turn.unwrap_or(0),
                prep_seen: prep,
                started_from_turn1: from_t1,
                alarm_run_verified: from_t1,
                alarm_race_verified: from_t1,
                ..Self::default()
            };
            if entering_prep {
                self.log.start_preparation();
            }
            if from_t1 && scenario == ScenarioKind::Uaf {
                self.uaf.history.init_turn1();
                // The director and reporter start at zero. Ryoka depends on the deck.
                self.card_bonds[6..8].fill(Some(0));
            }
            return next_id;
        }
        if hud_turn == Some(1) && !self.started_from_turn1 && self.last_turn == 0 {
            self.started_from_turn1 = true;
            self.alarm_run_verified = true;
            self.alarm_race_verified = true;
            if scenario == ScenarioKind::Uaf {
                self.uaf.history.init_turn1();
                self.card_bonds[6..8].fill(Some(0));
            }
        }
        if scene != SceneId::AlarmPrompt {
            self.alarm_prompt_consumed = false;
        }
        self.last_scene = scene;
        if let Some(t) = hud_turn.filter(|&v| v > 0) {
            self.last_turn = t;
        }
        self.active_run
            .as_ref()
            .expect("active run initialized")
            .2
            .clone()
    }
}
