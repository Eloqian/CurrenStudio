use super::{renderer, skill_shop::SkillShop};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};
use uma_core::*;
use uma_engine::flow::Point;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gesture {
    Tap(Point),
    Swipe(Point, Point, u32),
    Hold(Point, u32),
    Key(i32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedInput {
    pub scene: SceneId,
    pub turn: u16,
    pub gesture: Gesture,
}

/// A scripted encounter describes the game's hit targets and their effects independently
/// of the controller. The device boundary receives only raw gestures.
pub struct Encounter {
    pub hit: Gesture,
    pub next: SceneId,
    /// Navigation and external game events may carry scripted effects. Economic
    /// actions resolve their own effects from the game's tariff and inventory.
    pub navigation: Option<Vec<(&'static str, i32)>>,
}

pub struct State {
    pub scene: SceneId,
    pub balances: BTreeMap<&'static str, i32>,
    pub trace: Vec<RecordedInput>,
    pub encounter: Option<Encounter>,
    pub skill_shop: Option<SkillShop>,
    frame_id: u64,
    cached: Option<Frame>,
}

pub struct VirtualUmaWorld {
    pub mapper: ViewportMapper,
    state: Mutex<State>,
}

impl VirtualUmaWorld {
    pub fn new(size: (u32, u32), scene: SceneId, stock: &[(&'static str, i32)]) -> Self {
        let mut balances = BTreeMap::from([
            ("turn", 1),
            ("energy", 80),
            ("mood", 4),
            ("pt", 120),
            ("training_pt", 1),
            ("page", 0),
        ]);
        balances.extend(stock.iter().copied());
        Self {
            mapper: ViewportMapper::from_size(size.0, size.1).unwrap(),
            state: Mutex::new(State {
                scene,
                balances,
                trace: vec![],
                encounter: None,
                skill_shop: None,
                frame_id: 0,
                cached: None,
            }),
        }
    }
    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
    pub fn balance(&self, name: &str) -> i32 {
        self.state().balances[name]
    }
    pub fn point(&self, slot: usize) -> Point {
        renderer::center(renderer::slot(slot).pixels(&self.mapper).unwrap())
    }
    pub fn swipe(&self, later: bool) -> uma_engine::ListSwipe {
        let (a, b) = (self.point(8), self.point(2));
        let (from, to) = if later { (a, b) } else { (b, a) };
        uma_engine::ListSwipe {
            from,
            to,
            duration_ms: 320,
        }
    }
    fn dispatch(&self, gesture: Gesture) -> Result<(), DeviceError> {
        let mut s = self.state();
        let input = RecordedInput {
            scene: s.scene,
            turn: s.balances["turn"] as u16,
            gesture,
        };
        s.trace.push(input.clone());
        let page = s.balances["page"];
        let pt = s.balances["pt"];
        let (next, changes) = if s.scene == SceneId::SkillPurchase
            && let Some(shop) = &mut s.skill_shop
        {
            shop.apply(&input.gesture, &self.mapper, page, pt)?
        } else {
            let e = s.encounter.as_ref().ok_or_else(|| {
                DeviceError::InvalidInput(format!("unavailable control: {input:?}"))
            })?;
            if e.hit != input.gesture {
                return Err(DeviceError::InvalidInput(format!(
                    "expected {:?}, got {input:?}",
                    e.hit
                )));
            }
            let changes = if let Some(navigation) = &e.navigation {
                navigation.clone()
            } else {
                let slot = (0..12)
                    .find(|&i| input.gesture == Gesture::Tap(self.point(i)))
                    .ok_or_else(|| {
                        DeviceError::InvalidInput("unrecognized economic control".into())
                    })?;
                super::economy::activate(s.scene, slot, &s.balances)?
            };
            (e.next, changes)
        };
        let mut updated = s.balances.clone();
        for (key, delta) in changes {
            let quantity = updated.entry(key).or_default();
            *quantity = quantity
                .checked_add(delta)
                .filter(|n| *n >= 0)
                .ok_or_else(|| DeviceError::InvalidInput(format!("insufficient {key}")))?;
        }
        s.scene = next;
        s.balances = updated;
        s.encounter = None;
        s.cached = None;
        Ok(())
    }
}

impl DevicePort for VirtualUmaWorld {
    fn device_info(&self) -> DeviceInfo {
        DeviceInfo {
            backend: "virtual".into(),
            instance_index: 0,
            display_id: 0,
            dll_path: None,
            dll_sha256: None,
        }
    }
    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        let mut s = self.state();
        if s.cached.is_none() {
            s.cached = Some(renderer::render(
                &self.mapper,
                s.scene,
                s.balances["energy"],
                s.balances["mood"],
                s.balances["page"],
            ));
        }
        s.frame_id += 1;
        let mut frame = s.cached.clone().unwrap();
        frame.frame_id = s.frame_id;
        frame.captured_at_ms = 16 * s.frame_id;
        Ok(frame)
    }
    fn tap_device_px(&self, x: i32, y: i32) -> Result<(), DeviceError> {
        self.dispatch(Gesture::Tap((x, y)))
    }
    fn swipe_device_px(
        &self,
        x: i32,
        y: i32,
        end_x: i32,
        end_y: i32,
        ms: u32,
    ) -> Result<(), DeviceError> {
        self.dispatch(Gesture::Swipe((x, y), (end_x, end_y), ms))
    }
    fn long_press_device_px(&self, x: i32, y: i32, ms: u32) -> Result<(), DeviceError> {
        self.dispatch(Gesture::Hold((x, y), ms))
    }
    fn press_key(&self, key: i32) -> Result<(), DeviceError> {
        self.dispatch(Gesture::Key(key))
    }
}
