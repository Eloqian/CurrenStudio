use super::*;


#[test]
fn persisted_club_report_needs_identical_account_club_and_cn_day() {
    let root = std::env::temp_dir().join(format!("club-history-{}", std::process::id()));
    let config = root.join("config.json");
    let collect = |account: &str, club_id: &str, time, fans| {
        let mut session = ClubSession::new(Some(&config), None);
        let obs = StandaloneObservation {
            club_id: Some(club_id.into()),
            members: vec![("member".into(), fans)],
            last_members_page: true,
            ..Default::default()
        };
        let action = session.decide(SceneId::ClubMembers, &obs, Some(account), time);
        assert!(
            matches!(action, ActionIntent::Stop { reason } if reason == "club fan audit complete")
        );
        session.report().members[0].delta
    };
    let boundary = 21 * 3_600_000;
    assert_eq!(collect("a", "c", boundary - 2, 8), None);
    assert_eq!(collect("a", "c", boundary - 1, 12), Some(4));
    assert_eq!(collect("b", "c", boundary - 1, 3), None);
    assert_eq!(collect("a", "d", boundary - 1, 4), None);
    assert_eq!(collect("a", "c", boundary, 7), None);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn unknown_story_boundary_is_bounded_and_never_implies_completion() {
    let cfg = crate::SideStoryConfig {
        max_scroll_steps: 1,
        ..Default::default()
    };
    let mut scanner = SideStoryScanner::new(&cfg);
    let mut obs = crate::OwnedSideStoryObs {
        frame_id: 1,
        ..Default::default()
    };
    assert!(matches!(
        scanner.step(&obs.as_borrowed()),
        SideStoryOutcome::Act(ActionIntent::Wait { .. })
    ));
    obs.frame_id += 1;
    assert!(matches!(
        scanner.step(&obs.as_borrowed()),
        SideStoryOutcome::Act(ActionIntent::Stop { .. })
    ));
}
