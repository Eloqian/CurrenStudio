use super::world::*;
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use uma_core::*;
use uma_engine::flow::Point;
use uma_engine::*;
use uma_vision::ScreenSnapshot;

pub type Size = (u32, u32);
pub type Delta = (&'static str, i32);

#[derive(Default, Clone, Copy, Debug, serde::Serialize)]
pub struct Counts {
    pub steps: usize,
    pub gestures: usize,
}
impl std::ops::AddAssign for Counts {
    fn add_assign(&mut self, rhs: Self) {
        self.steps += rhs.steps;
        self.gestures += rhs.gestures;
    }
}

pub struct Scratch(pub PathBuf);
impl Scratch {
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "uma-world-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("create scratch: {e}"),
            }
        }
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("remove private simulator directory");
    }
}

pub struct View {
    pub game: CommittedSnapshot,
    pub screen: ScreenSnapshot,
}
impl View {
    pub fn context<'a>(&'a self, cfg: &'a AppConfig) -> ScenarioContext<'a> {
        ScenarioContext::new(&self.game, &self.screen, cfg, self.screen.frame_id * 16)
    }
}

pub struct Sim {
    pub world: Arc<VirtualUmaWorld>,
    pub router: ScenarioRouter,
    pub authority: StateCommitter,
    pub executor: ActionExecutor<VirtualUmaWorld>,
    scenario: ScenarioKind,
    steps: usize,
    _scratch: Scratch,
}

impl Sim {
    pub fn new(size: Size, scenario: ScenarioKind, scene: SceneId, stock: &[Delta]) -> Self {
        let world = Arc::new(VirtualUmaWorld::new(size, scene, stock));
        world
            .state()
            .balances
            .insert("turn_limit", i32::from(scenario.max_turn()));
        let scratch = Scratch::new();
        let authority = StateCommitter::new("sim", StateSource::Vision);
        let executor =
            ActionExecutor::open(world.clone(), &scratch.0.join("journal"), &authority).unwrap();
        let mut sim = Self {
            world,
            authority,
            executor,
            scenario,
            steps: 0,
            _scratch: scratch,
            router: ScenarioRouter::new(Default::default(), Watchdog::new(2500, 10000, 30000, 0)),
        };
        sim.commit();
        sim
    }
    pub fn p(&self, slot: usize) -> Point {
        self.world.point(slot)
    }
    pub fn n(&self, key: &str) -> i32 {
        self.world.balance(key)
    }
    pub fn scene(&self) -> SceneId {
        self.world.state().scene
    }
    pub fn counts(&self) -> Counts {
        Counts {
            steps: self.steps,
            gestures: self.world.state().trace.len(),
        }
    }
    pub fn proposal(&self) -> StateProposal {
        let s = self.world.state();
        StateProposal {
            run_id: "career".into(),
            source: StateSource::Vision,
            source_epoch: self.authority.current_epoch(),
            scenario: self.scenario,
            scene: s.scene,
            turn: s.balances["turn"] as u16,
            max_turn: self.scenario.max_turn(),
            input_rev: 1,
            vital: s.balances["energy"] as u16,
            mood: s.balances["mood"] as u8,
            skill_pt: s.balances["pt"] as u32,
            five_status: [240; 5],
            has_illness: false,
            conversion_phase: "observed".into(),
            conversion_ready: true,
            validity: Some(uma_engine::VisionObservationValidity::ALL),
        }
    }
    fn commit(&mut self) {
        self.authority.commit(self.proposal()).unwrap();
    }
    pub fn view(&self) -> View {
        let game = self.authority.latest().unwrap().clone();
        let screen = ScreenSnapshot {
            scene: game.scene,
            frame_id: game.identity.commit_seq.0,
            confidence: 1.,
            stable: true,
        };
        View { game, screen }
    }
    pub fn decide(&mut self, ctx: &ScenarioContext<'_>) -> ActionIntent {
        let d = self.router.decide(ctx);
        assert_eq!(d.identity, self.authority.latest().unwrap().identity);
        assert_eq!(d.frame_id, ctx.screen.frame_id);
        d.intent
    }
    pub fn quiet(&mut self, a: ActionIntent, stop: bool, reason: &str) {
        let before = self.counts();
        let v = self.view();
        self.executor
            .execute(&self.authority, &v.game.identity, &v.screen, &a)
            .unwrap();
        assert!(
            match &a {
                ActionIntent::Wait { reason: r, .. } => !stop && r.contains(reason),
                ActionIntent::Stop { reason: r } => stop && r.contains(reason),
                _ => false,
            },
            "unexpected {a:?}, wanted {reason}"
        );
        assert_eq!(self.counts().gestures, before.gestures);
        self.steps += 1;
    }
    pub fn tap(&mut self, a: ActionIntent, slot: usize, next: SceneId, changes: &[Delta]) {
        assert!(matches!(a, ActionIntent::Tap { .. }), "{a:?}");
        self.dispatch(a, Gesture::Tap(self.p(slot)), next, changes)
    }
    pub fn spend(
        &mut self,
        a: ActionIntent,
        kind: ConsumableKind,
        slot: usize,
        next: SceneId,
        changes: &[Delta],
    ) {
        assert!(
            matches!(a,ActionIntent::ConsumableTap{consumable,..} if consumable==kind),
            "{a:?}"
        );
        assert!(!changes.is_empty());
        self.dispatch(a, Gesture::Tap(self.p(slot)), next, changes)
    }
    pub fn scroll(&mut self, a: ActionIntent, later: bool, next: SceneId) {
        let swipe = self.world.swipe(later);
        self.dispatch(
            a,
            Gesture::Swipe(swipe.from, swipe.to, swipe.duration_ms),
            next,
            &[("page", if later { 1 } else { -1 })],
        );
    }
    pub fn dispatch(&mut self, a: ActionIntent, hit: Gesture, next: SceneId, changes: &[Delta]) {
        let before = self.view();
        let previous = self.world.state().balances.clone();
        let count = self.counts().gestures;
        if before.screen.scene != SceneId::SkillPurchase || self.world.state().skill_shop.is_none()
        {
            self.world.state().encounter = Some(Encounter {
                hit: hit.clone(),
                next,
                navigation: (!matches!(a, ActionIntent::ConsumableTap { .. }))
                    .then(|| changes.to_vec()),
            });
        }
        self.executor
            .execute(&self.authority, &before.game.identity, &before.screen, &a)
            .unwrap();
        {
            let s = self.world.state();
            assert_eq!(s.trace.len(), count + 1);
            assert_eq!(
                s.trace[count],
                RecordedInput {
                    scene: before.screen.scene,
                    turn: before.game.turn,
                    gesture: hit
                }
            );
            assert_eq!(s.scene, next);
        }
        self.commit();
        let after = self.view();
        assert_eq!(
            after.game.identity.commit_seq.0,
            before.game.identity.commit_seq.0 + 1
        );
        let mut receipt = Vec::new();
        for &(name, delta) in changes {
            let old = previous.get(name).copied().unwrap_or_default();
            let observed = self.n(name);
            assert_eq!(observed - old, delta, "{name}");
            receipt.push(format!("{name} {old}->{observed}"));
        }
        if let ActionIntent::ConsumableTap {
            action_key,
            consumable,
            ..
        } = a
        {
            let tx = self.executor.ledger().active().unwrap().clone();
            assert_eq!(
                (tx.kind, tx.action_key, tx.state),
                (consumable, action_key, TxState::Dispatched)
            );
            assert_eq!(
                self.executor
                    .reconcile(
                        &self.authority,
                        &after.game.identity,
                        tx.tx_id,
                        &receipt.join(", ")
                    )
                    .unwrap()
                    .state,
                TxState::Reconciled
            );
        }
        assert!(self.executor.ledger().active().is_none());
        self.steps += 1;
    }
}
