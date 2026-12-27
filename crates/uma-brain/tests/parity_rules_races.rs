use uma_brain::*;
use uma_core::*;

#[test]
fn race_aptitudes_and_styles_follow_each_offer() {
    let offer = |id| RaceOffer {
        race_id: id,
        name: String::new(),
        grade: RaceGrade::G1,
        expected_fans: 100,
        target: None,
    };
    let mut ctx = RaceTurnContext {
        available_races: vec![offer(1), offer(2)],
        aptitudes: [7, 6, 5, 4],
        ..Default::default()
    };
    let mut cfg = RaceScheduleConfig {
        min_aptitude_grade: Some('A'),
        enable_optional_g1: true,
        single_front_style: Some(RunningStyle::Pace),
        ..Default::default()
    };
    assert!(!RacePlanner::plan(&ctx, &cfg).enter_race);
    ctx.course_aptitudes.extend([(1, 5), (2, 6)]);
    assert_eq!(
        RacePlanner::plan(&ctx, &cfg).resolved_style,
        RunningStyle::Front
    );
    ctx.other_front_runners.insert(2, 0);
    let decision = RacePlanner::plan(&ctx, &cfg);
    assert_eq!(
        (decision.race_id, decision.resolved_style),
        (Some(2), RunningStyle::Pace)
    );
    cfg.per_race_style_overrides.insert(2, RunningStyle::End);
    assert_eq!(
        RacePlanner::plan(&ctx, &cfg).resolved_style,
        RunningStyle::End
    );
    ctx.is_goal_race_turn = true;
    ctx.goal_race_id = Some(1);
    assert_eq!(RacePlanner::plan(&ctx, &cfg).race_id, Some(1));
}
