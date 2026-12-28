//! Shop evidence and obligations shared by planning, checkout and final release.
use super::VisionSkillShopController;
use crate::CommittedSnapshot;
use std::hash::{DefaultHasher, Hash, Hasher};
use uma_brain::GameCatalog;
use uma_core::{AppConfig, SceneId};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize)]
pub enum SkillVisitPhase {
    MidCareer,
    PostCareer,
    #[default]
    Unknown,
}

pub(crate) fn skill_policy_signature(config: &AppConfig) -> u64 {
    let policy = (
        &config.skill_prefs,
        &config.factor_targets.white_weights,
        config.factor_targets.white_weight,
        config.factor_targets.star_percent.white,
    );
    let mut hash = DefaultHasher::new();
    serde_json::to_vec(&policy).expect("serializable skill policy").hash(&mut hash);
    hash.finish()
}

impl VisionSkillShopController {
    /// Only positive evidence survives within the current session. A cold shop or
    /// a handoff cannot establish MidCareer from a missing final-hub marker.
    pub(crate) fn observe_visit_phase(&mut self, game: &CommittedSnapshot, scene: SceneId, post: bool, left_paid: bool) {
        if matches!(self.phase, super::state::ShopPhase::AwaitingDebit) {
            if !left_paid {
                return;
            }
            // The journal closed the payment on a picture this shop did not act on.
            self.record_purchase(None);
            self.phase = Default::default();
            self.drop_cart();
        }
        use SkillVisitPhase::*;
        let phase = match scene {
            SceneId::CultivationLobby | SceneId::Training | SceneId::RaceEntry | SceneId::RaceResult => MidCareer,
            SceneId::SkillPurchase if post || (game.max_turn > 0 && game.turn >= game.max_turn
                && game.observed_validity().is_some_and(|v| v.turn)) => PostCareer,
            _ => Unknown,
        };
        self.sync_visit(scene, &game.identity, game.turn, phase);
    }

    pub(crate) fn visit_phase(&self) -> SkillVisitPhase {
        self.visit_phase
    }
}

fn has_ellipsis_title(name: &str) -> bool {
    name.contains('…')
        || name.contains('⋯')
        || name.contains("...")
        || name.contains("·!")
        || name.contains("·！")
        || name.contains("・!")
        || name.contains("・！")
        || name.contains("•!")
        || name.contains("•！")
}

pub(super) fn card_title_trusted(
    card: &uma_vision::SkillShopCard,
    catalog: Option<&GameCatalog>,
) -> bool {
    if (0.90..=1.0).contains(&card.confidence) {
        return true;
    }
    let Some(cat) = catalog else { return false };
    if !(0.75..0.90).contains(&card.confidence) { return false; }
    if card.state == uma_vision::SkillPlusState::Acquired && card.confidence >= 0.78 {
        return cat.acquired_title(&card.name_ocr).is_some();
    }
    if !has_ellipsis_title(&card.name_ocr) && (card.confidence < 0.78
        || card.name_ocr.chars().count() < 5 || card.name_ocr.ends_with(['○', '◎']))
    {
        return false;
    }
    let expect_buyable = card.state != uma_vision::SkillPlusState::Acquired;
    let peers = cat.exact_skill_peers(&card.name_ocr);
    if peers.len() == 1 {
        return true;
    }
    let mut matching = peers.into_iter().filter(|s| (s.cost > 0) == expect_buyable);
    matching.next().is_some() && matching.next().is_none()
}

#[cfg(test)]
mod trust_tests {
    use super::*;
    use uma_brain::CatalogSkill;
    use uma_vision::{SkillPlusState, SkillShopCard};

    fn shop_card(name: &str, conf: f32, state: SkillPlusState) -> SkillShopCard {
        SkillShopCard {
            name_ocr: name.into(),
            confidence: conf,
            cost: Some(110),
            gold: None,
            hint_discount_pct: None,
            state,
            card_y_norm: 0.4,
            plus_tap: None,
            minus_tap: None,
        }
    }

    fn skill(id: u32, name: &str, cost: i32, grade: i32) -> CatalogSkill {
        CatalogSkill {
            id,
            name: name.into(),
            group_id: (id / 10) as i32,
            rarity: 1,
            rate: 1,
            grade,
            cost,
            display_order: id as i32,
            category: 0,
        }
    }

    #[test]
    fn relaxed_confidence_rejects_circle_pairs_and_allows_exact_ellipsis_titles() {
        let cat = GameCatalog::from_parts(
            vec![],
            vec![
                skill(200052, "阪神赛场○", 90, 129),
                skill(200051, "阪神赛场◎", 110, 174),
                skill(100021, "决不让出领头的景色……！", 0, 340),
                skill(900021, "决不让出领头的景色……！", 200, 180),
            ]);
        assert!(!card_title_trusted(&shop_card("阪神赛场○", 0.84, SkillPlusState::Available), Some(&cat)));
        assert!(!card_title_trusted(&shop_card("阪神赛场◎", 0.84, SkillPlusState::Available), Some(&cat)));
        assert!(card_title_trusted(&shop_card("阪神赛场○", 0.92, SkillPlusState::Available), Some(&cat)));
        assert!(card_title_trusted(&shop_card("决不让出领头的景色·！", 0.79, SkillPlusState::Acquired), Some(&cat)));
        assert!(card_title_trusted(&shop_card("决不让出领头的景色·！", 0.79, SkillPlusState::Available), Some(&cat)));
        assert!(!card_title_trusted(&shop_card("决不让出领头的景色…", 0.79, SkillPlusState::Acquired), Some(&cat)));
    }
}
