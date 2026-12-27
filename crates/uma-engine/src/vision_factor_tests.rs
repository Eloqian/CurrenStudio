use super::*;
use crate::runtime_tests::{proposal, screen};
use uma_core::{AppConfig, ScenarioKind, StateSource};
use uma_vision::{ObservedFactorRow, RerollCost, UniversalScreenHit as Modal};
use uma_core::FactorTargetConfig;
use uma_vision::factor_scan::FactorViewport;

fn factor_step(
    ctrl: &mut VisionFactorCarouselController, router: &mut ScenarioRouter,
    ctx: ScenarioContext<'_>, controls: &ObservedControls,
) -> ActionIntent {
    ctrl.drive(router, &ctx, controls, None, ctx.now_ms).map_or_else(|| router.decide(&ctx).intent, |(intent, _)| intent)
}

fn mk_roll(
    idx: u8,
    count: u8,
    blue: (u8, u8),
    red: (&str, u8),
    white: &[(&str, u8)],
) -> ObservedFactorScreen {
    ObservedFactorScreen {
        viewport: FactorViewport { at_top: Some(true), at_bottom: Some(true), ..Default::default() },
        blue_stat: Some(blue.0),
        blue_stars: blue.1,
        red_tag: Some(red.0.into()),
        red_stars: red.1,
        green_stars: 2,
        white_factors: white
            .iter()
            .map(|(n, s)| ObservedFactorRow {
                name: (*n).into(),
                stars: *s,
            })
            .collect(),
        confirm_tap: Some((360, 1180)),
        carousel_index: Some(idx),
        carousel_count: Some(count),
        carousel_prev_tap: Some((60, 150)),
        carousel_next_tap: Some((660, 150)),
        ..Default::default()
    }
}

#[test]
fn scans_all_rolls_scores_with_compare_rolls_and_navigates_shortest_path() {
    let mut cfg = AppConfig::default();
    cfg.factor_targets.blue_weights = [100, 10, 80, 5, 60];
    cfg.factor_targets.red_weights.insert("sprint".into(), 100);
    let mut router = ScenarioRouter::new(Default::default(), crate::Watchdog::new(5_000, 20_000, 60_000, 0));
    let mut ctrl = VisionFactorCarouselController::default();
    let mut p = proposal("r1");
    p.source = StateSource::Vision;
    p.scenario = ScenarioKind::Uaf;
    let game = crate::StateCommitter::new("test", StateSource::Vision).commit(p).unwrap();
    let rolls = [
        mk_roll(0, 4, (3, 3), ("medium", 1), &[("东京英里赛", 2)]),
        mk_roll(1, 4, (0, 2), ("turf", 2), &[]),
        mk_roll(2, 4, (0, 3), ("sprint", 2), &[("URA决赛", 2)]),
        mk_roll(3, 4, (1, 2), ("sprint", 1), &[]),
    ];
    let step = |ctrl: &mut VisionFactorCarouselController, router: &mut ScenarioRouter, g: &crate::CommittedSnapshot, fid: u64, roll: ObservedFactorScreen, t: u64| {
        let mut unk = screen(SceneId::Unknown);
        unk.frame_id = fid * 10;
        unk.stable = false;
        assert!(ctrl.drive(router, &ScenarioContext::new(g, &unk, &cfg, t - 20), &ObservedControls::default(), None, t - 20).is_none());
        let mut scr = screen(SceneId::FactorResult);
        scr.frame_id = fid;
        let ctx = ScenarioContext::new(g, &scr, &cfg, t);
        let controls = ObservedControls { factor_screen: Some(roll), ..Default::default() };
        let intent = factor_step(ctrl, router, ctx, &controls);
        ctrl.note_dispatched(fid, t, &intent);
        intent
    };
    assert!(matches!(step(&mut ctrl, &mut router, &game, 1, rolls[0].clone(), 100), ActionIntent::Tap { x: 660, reason, .. } if reason == "scan next factor roll"));
    assert!(matches!(step(&mut ctrl, &mut router, &game, 2, rolls[0].clone(), 300), ActionIntent::Wait { reason, .. } if reason == "await carousel transition"));
    assert!(matches!(step(&mut ctrl, &mut router, &game, 3, rolls[1].clone(), 400), ActionIntent::Tap { x: 660, reason, .. } if reason == "scan next factor roll"));
    assert!(matches!(step(&mut ctrl, &mut router, &game, 4, rolls[2].clone(), 600), ActionIntent::Tap { x: 660, reason, .. } if reason == "scan next factor roll"));
    assert!(matches!(step(&mut ctrl, &mut router, &game, 5, rolls[3].clone(), 800), ActionIntent::Tap { x: 60, reason, .. } if reason == "navigate to best factor roll"));
    assert!(matches!(step(&mut ctrl, &mut router, &game, 6, rolls[2].clone(), 1000), ActionIntent::Tap { x: 360, y: 1180, reason } if reason == "confirm vision factors"));

    let (mut back, mut p2) = (VisionFactorCarouselController::default(), proposal("r2"));
    p2.source = StateSource::Vision;
    p2.scenario = ScenarioKind::Uaf;
    let game2 = crate::StateCommitter::new("test2", StateSource::Vision).commit(p2).unwrap();
    assert!(matches!(step(&mut back, &mut router, &game2, 11, rolls[3].clone(), 2000), ActionIntent::Tap { x: 60, reason, .. } if reason == "scan prev factor roll"));
    assert!(matches!(step(&mut back, &mut router, &game2, 12, rolls[2].clone(), 2200), ActionIntent::Tap { x: 60, reason, .. } if reason == "scan prev factor roll"));
    assert!(matches!(step(&mut back, &mut router, &game2, 13, rolls[1].clone(), 2400), ActionIntent::Tap { x: 60, reason, .. } if reason == "scan prev factor roll"));
    assert!(matches!(step(&mut back, &mut router, &game2, 14, rolls[0].clone(), 2600), ActionIntent::Tap { x: 660, reason, .. } if reason == "navigate to best factor roll"));
    assert!(matches!(step(&mut back, &mut router, &game2, 15, rolls[1].clone(), 2800), ActionIntent::Tap { x: 660, reason, .. } if reason == "navigate to best factor roll"));
    assert!(matches!(step(&mut back, &mut router, &game2, 16, rolls[2].clone(), 3000), ActionIntent::Tap { x: 360, y: 1180, reason } if reason == "confirm vision factors"));
}

#[test]
fn cards_are_compared_by_what_was_read_of_them() {
    let mut rolls = BTreeMap::from([
        (0, mk_roll(0, 2, (0, 3), ("mile", 1), &[("other", 1)])),
        (1, mk_roll(1, 2, (0, 3), ("mile", 1), &[("Target★", 1)])),
    ]);
    let cfg = FactorTargetConfig {
        groups: vec![uma_core::FactorConditionGroup {
            min_blue_stars: 3, required_white_tags: vec!["target".into()], weight: 100, ..Default::default()
        }],
        ..Default::default()
    };
    let ranked = |rolls: &BTreeMap<_, _>| scoring::rank(rolls, &cfg).iter().map(|r| (r.lottery_id, r.factors.len())).collect::<Vec<_>>();
    assert_eq!(ranked(&rolls), [(1, 4), (0, 4)]);
    // An unread white row brings nothing, and one of two equal names was misread.
    let row = |name: &str, stars| ObservedFactorRow { name: name.into(), stars };
    rolls.get_mut(&1).unwrap().white_factors.extend([row("", 1), row("unread", 0), row("Target★", 2)]);
    assert_eq!(ranked(&rolls), [(1, 4), (0, 4)]);
    // Without a legible blue or red factor a card cannot be compared. The others still are.
    rolls.get_mut(&0).unwrap().blue_stars = 0;
    assert_eq!(ranked(&rolls), [(1, 4)]);
    rolls.insert(1, ObservedFactorScreen::default());
    assert_eq!(ranked(&rolls), []);
}

#[path = "vision_factor/regressions.rs"]
mod regressions;
