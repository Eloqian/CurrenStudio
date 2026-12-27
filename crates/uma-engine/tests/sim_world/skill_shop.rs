use super::{harness::Delta, renderer, world::Gesture};
use uma_core::{DeviceError, SceneId, ViewportMapper};

/// Server-side quotes stay attached to their catalog rows as the list scrolls.
/// A discounted skill is on the second page, between two regular-price skills.
pub struct SkillShop {
    catalog: [(u32, u32); 6],
    pub learned: Vec<(u32, u32)>,
    destination: SceneId,
}
impl SkillShop {
    pub fn new(skill: (u32, u32), destination: SceneId) -> Self {
        Self {
            catalog: [(101, 12), (102, 60), (103, 35), (104, 20), skill, (106, 38)],
            learned: vec![],
            destination,
        }
    }
    pub fn page(&self, page: i32) -> &[(u32, u32)] {
        let start = 3 * page as usize;
        &self.catalog[start..start + 3]
    }
    pub fn apply(
        &mut self,
        gesture: &Gesture,
        mapper: &ViewportMapper,
        page: i32,
        pt: i32,
    ) -> Result<(SceneId, Vec<Delta>), DeviceError> {
        let contains = |region: uma_vision::AnchoredRegion, (x, y): (i32, i32)| {
            let r = region.pixels(mapper).unwrap();
            (r.x as i32..(r.x + r.width) as i32).contains(&x)
                && (r.y as i32..(r.y + r.height) as i32).contains(&y)
        };
        match *gesture {
            Gesture::Swipe(from, to, ms) if (100..=800).contains(&ms) && from.0 == to.0 => {
                let travel = (from.1 - to.1) as f64 / mapper.raw_height as f64;
                if travel > 0.2 && page == 0 {
                    return Ok((SceneId::SkillPurchase, vec![("page", 1)]));
                }
                if travel < -0.2 && page == 1 {
                    return Ok((SceneId::SkillPurchase, vec![("page", -1)]));
                }
            }
            Gesture::Tap(point) if contains(renderer::slot(0), point) => {
                return Ok((self.destination, vec![]));
            }
            Gesture::Tap(point) => {
                for (i, &(id, cost)) in self.page(page).iter().enumerate() {
                    if contains(renderer::row(i).region, point)
                        && cost <= pt as u32
                        && !self.learned.contains(&(id, cost))
                    {
                        self.learned.push((id, cost));
                        return Ok((
                            SceneId::SkillPurchase,
                            vec![("pt", -(cost as i32)), ("learned_skill", id as i32)],
                        ));
                    }
                }
            }
            _ => {}
        }
        Err(DeviceError::InvalidInput(format!(
            "unavailable skill control on page {page}: {gesture:?}"
        )))
    }
}
