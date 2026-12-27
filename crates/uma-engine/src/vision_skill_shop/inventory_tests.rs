use super::{opt_tests::*, *};
use crate::ObservedControls;
use uma_vision::ObservedScrollbar;

#[test]
fn final_exact_debit_replaces_predecessors() {
    let (g, cat, prefs) = (vision_game(290), opt_catalog(), opt_prefs());
    let mut ctrl = VisionSkillShopController::default();
    ctrl.sync_scene(g.scene, &g.identity, g.turn);
    let mut shop = bar_shop(
        290,
        vec![
            card("顺时针◎", Some(110), SkillPlusState::Available),
            card("王牌较量", Some(180), SkillPlusState::Available),
            card("顺时针○", None, SkillPlusState::Acquired),
            card("正面较量", None, SkillPlusState::Acquired),
            card("短途齿轮", None, SkillPlusState::Acquired),
        ],
        ObservedScrollbar {
            at_top: true,
            at_bottom: true,
            ..Default::default()
        },
        None,
    );
    for frame in 1..=3 {
        let (f, m) = blank_frame(frame, 10);
        let (action, _) = ctrl.decide(&f, &m, &g, frame, &shop, Some(&cat), &prefs, false);
        ctrl.note_dispatched(frame, &g, &action);
        if let ShopPhase::AwaitingStage(step) = &ctrl.phase {
            let skill = cat.skill_by_id(step.skill_id).unwrap();
            let row = shop
                .cards
                .iter_mut()
                .find(|c| c.name_ocr == skill.name)
                .unwrap();
            row.state = SkillPlusState::Disabled;
            row.plus_tap = None;
            shop.skill_pt = shop.skill_pt.unwrap().checked_sub(step.cost);
            shop.confirm_tap = Some((40, 120));
        }
    }
    assert!(matches!(ctrl.phase, ShopPhase::AwaitingModal));
    let controls = ObservedControls {
        skill_modal: Some(SkillModal::Checkout { before: 290, after: 0,
            labels: vec!["顺时针◎".into(), "王牌较量".into()],
        }),
        ..Default::default()
    };
    let confirm = ctrl.confirm_batch(&g, &controls, Some(&cat), (70, 145));
    ctrl.note_dispatched(4, &g, &confirm);
    ctrl.clear_uncommitted();
    let prior = ctrl.completed_learned(&g.identity).unwrap().to_vec();
    assert!(prior.contains(&200012) && prior.contains(&201902));
    shop.confirm_tap = None;
    for (frame, sp, pending) in [(5, None, false), (6, Some(1), false), (7, Some(0), true)] {
        let (f, m) = blank_frame(frame, 10);
        shop.skill_pt = sp;
        let (a, _) = ctrl.decide(&f, &m, &g, frame, &shop, Some(&cat), &prefs, pending);
        assert!(matches!(a, ActionIntent::Wait { .. }));
        assert_eq!(ctrl.completed_learned(&g.identity), Some(prior.as_slice()));
    }
    let (f, m) = blank_frame(8, 10);
    let (a, _) = ctrl.decide(&f, &m, &g, 8, &shop, Some(&cat), &prefs, false);
    assert!(matches!(a, ActionIntent::Tap { reason, .. } if reason == "finish vision skill shop"));
    ctrl.sync_scene(SceneId::FactorResult, &g.identity, g.turn);
    let learned = ctrl.completed_learned(&g.identity).unwrap();
    assert_eq!(learned.len(), 3);
    assert!([200011, 201901, 200652].iter().all(|id| learned.contains(id)));
}

#[test]
fn purchase_preserves_ungrouped_skills_and_requires_complete_inventory() {
    let catalog = opt_catalog();
    let skills = [201902, 200012]
        .into_iter()
        .map(|id| {
            let mut skill = catalog.skill_by_id(id).unwrap().clone();
            skill.group_id = 0;
            skill
        })
        .collect();
    let cat = GameCatalog::from_parts(vec![], skills);
    let mut ctrl = VisionSkillShopController {
        staged: [(201902, 180)].into(),
        ..Default::default()
    };
    assert_eq!(ctrl.learned_after_purchase(&cat), None);
    ctrl.learned = Some(vec![200012]);
    assert_eq!(
        ctrl.learned_after_purchase(&cat),
        Some(vec![201902, 200012])
    );
}
