use uma_core::*;
use uma_engine::*;
use uma_vision::ObservedScrollbar;

const NEXT: ScrollGesture = ScrollGesture { from: (2, 9), to: (2, 1), duration_ms: 300 };

#[test]
fn roster_requires_progress() {
    let mut audit = ClubFanAuditFlow::default();
    let rows = [("a".into(), 1)];
    let incomplete = audit.decide(SceneId::ClubMembers, &rows, None, false);
    assert!(matches!(incomplete, ActionIntent::Stop { reason } if reason.contains("incomplete")));
    assert!(audit.members().is_empty());
    assert!(matches!(audit.decide(SceneId::ClubMembers, &rows, Some(NEXT), false), ActionIntent::Swipe { .. }));
    assert!(
        matches!(audit.decide(SceneId::ClubMembers, &rows, Some(NEXT), false), ActionIntent::Stop { reason } if reason.contains("advance"))
    );

}

#[test]
fn scoped_club_history() {
    let scope = ClubAuditScope { account: "a", club: "b", cn_day: 4 };
    let prior = [MemberFanDelta { member: "=x".into(), fans: 15, delta: None }];
    for (old, delta) in [
        (scope, Some(-5)),
        (ClubAuditScope { account: "c", ..scope }, None),
        (ClubAuditScope { club: "d", ..scope }, None),
        (ClubAuditScope { cn_day: 3, ..scope }, None),
    ] {
        let mut flow = ClubFanAuditFlow::scoped(scope, Some((old, &prior)));
        let page = [("=x".into(), 10), ("b".into(), 11)];
        let next = [("b".into(), 11), ("c".into(), 12)];
        assert!(matches!(flow.decide(SceneId::ClubMembers, &page, Some(NEXT), false), ActionIntent::Swipe { .. }));
        assert!(
            matches!(flow.decide(SceneId::ClubMembers, &next, None, true), ActionIntent::Stop { reason } if reason == "club fan audit complete")
        );
        assert_eq!(flow.members().len(), 3);
        assert_eq!(flow.members()[0].delta, delta);
        assert!(flow.to_csv().contains("'=x"));
    }
    let mut flow = ClubFanAuditFlow::default();
    let dup = [("a".into(), 1), ("a".into(), 2)];
    assert!(
        matches!(flow.decide(SceneId::ClubMembers, &dup, None, true), ActionIntent::Stop { reason } if reason.contains("ambiguous"))
    );
    assert!(flow.members().is_empty());
}




fn story(frame_id: u64) -> SideStoryObs<'static> {
    SideStoryObs {
        frame_id,
        entries: &[],
        confirm_modal_button: None,
        scrollbar: ObservedScrollbar::default(),
        content_sig: Some(frame_id),
        scroll_down: None,
        terminal: None,
    }
}

fn sent(scanner: &mut SideStoryScanner, action: SideStoryOutcome, x: i32) {
    let SideStoryOutcome::Act(tap @ ActionIntent::Tap { .. }) = action else { panic!("{action:?}") };
    assert!(matches!(tap, ActionIntent::Tap { x: hit, .. } if hit == x));
    scanner.note_dispatched(&tap);
}

#[test]
fn story_dispatch_and_categories() {
    use StoryCategory::*;
    let cfg =
        SideStoryConfig { enabled_categories: vec![Main, Character, Event, Extra, Side], ..Default::default() };
    let mut scanner = SideStoryScanner::new(&cfg);
    let nav = StoryNavigation { category: Some(Main), return_to_list: Some((3, 2)), ..Default::default() };
    let entries = [SideStoryEntry { target: (1, 2), has_unclaimed_carrot: false, unread: true, locked: false }];
    let obs = SideStoryObs { entries: &entries, ..story(1) };
    assert!(matches!(scanner.step(&obs), SideStoryOutcome::Act(ActionIntent::Wait { .. })));
    let action = scanner.step_with_navigation(nav, &SideStoryObs { frame_id: 2, ..obs.clone() });
    sent(&mut scanner, action, 1);
    let confirm = SideStoryObs { confirm_modal_button: Some((2, 2)), ..story(3) };
    let action = scanner.step_with_navigation(nav, &confirm);
    sent(&mut scanner, action, 2);
    let action = scanner.step_with_navigation(StoryNavigation { playback: Some((4, 1)), ..nav }, &story(4));
    sent(&mut scanner, action, 4);
    for (i, term) in [(5, StoryTerminalState::ChapterRead), (7, StoryTerminalState::LockedChapter)] {
        let action = scanner.step_with_navigation(nav, &SideStoryObs { terminal: Some(term), ..story(i) });
        sent(&mut scanner, action, 3);
        let action = scanner
            .step_with_navigation(nav, &SideStoryObs { frame_id: i + 1, content_sig: Some(i + 1), ..obs.clone() });
        sent(&mut scanner, action, 1);
    }
    for (idx, category) in cfg.enabled_categories.iter().enumerate() {
        let next_category = cfg.enabled_categories.get(idx + 1).map(|c| (*c, (5, 2)));
        let cur = StoryNavigation { category: Some(*category), next_category, ..nav };
        let term = SideStoryObs { terminal: Some(StoryTerminalState::CategoryComplete), ..story(9 + idx as u64) };
        let out = scanner.step_with_navigation(cur, &term);
        if next_category.is_some() {
            sent(&mut scanner, out, 5);
        } else {
            assert_eq!(out, SideStoryOutcome::Terminal(StoryTerminalState::CategoryComplete));
        }
    }
}

#[test]
fn story_caps_are_not_coverage() {
    let mut scanner =
        SideStoryScanner::new(&SideStoryConfig { max_scroll_steps: 1, ..Default::default() });
    let mut obs = SideStoryObs { scroll_down: Some(NEXT), ..story(1) };
    assert!(matches!(scanner.step(&obs), SideStoryOutcome::Act(ActionIntent::Wait { .. })));
    obs.scrollbar.has_bar = true;
    obs.frame_id = 2;
    scanner.step(&obs);
    obs.frame_id += 1;
    let SideStoryOutcome::Act(a @ ActionIntent::Swipe { .. }) = scanner.step(&obs) else { panic!() };
    scanner.note_dispatched(&a);
    obs.frame_id += 1;
    obs.content_sig = Some(2);
    assert!(matches!(scanner.step(&obs), SideStoryOutcome::Act(ActionIntent::Stop { .. })));
    obs.frame_id += 1;
    obs.scrollbar.at_bottom = true;
    assert_eq!(scanner.step(&obs), SideStoryOutcome::ReachedBottom);
}


#[test]
fn only_dispatched_rewards_arm_confirm() {
    let cfg = SideStoryConfig { enabled_categories: vec![StoryCategory::Side], ..Default::default() };
    let mut scanner = SideStoryScanner::new(&cfg);
    let entries = [SideStoryEntry { target: (2, 2), has_unclaimed_carrot: true, unread: false, locked: false }];
    let mut list = SideStoryObs { entries: &entries, ..story(1) };
    let mut nav = StoryNavigation { category: Some(StoryCategory::Main), ..Default::default() };
    assert!(matches!(scanner.step_with_navigation(nav, &list), SideStoryOutcome::Act(ActionIntent::Wait { .. })));
    nav.category = Some(StoryCategory::Side);
    list.frame_id = 2;
    scanner.step_with_navigation(nav, &list);
    assert_eq!(scanner.local_carrot_hits(), 0);
    let mut modal = SideStoryObs { confirm_modal_button: Some((3, 1)), ..story(3) };
    assert!(matches!(scanner.step_with_navigation(nav, &modal), SideStoryOutcome::Act(ActionIntent::Wait { .. })));
    list.frame_id = 4;
    let act = scanner.step_with_navigation(nav, &list);
    sent(&mut scanner, act, 2);
    assert_eq!(scanner.local_carrot_hits(), 1);
    modal.frame_id = 5;
    let act = scanner.step_with_navigation(nav, &modal);
    sent(&mut scanner, act, 3);
    list.frame_id = 6;
    assert!(matches!(scanner.step_with_navigation(nav, &list), SideStoryOutcome::Act(ActionIntent::Stop { .. })));
}
