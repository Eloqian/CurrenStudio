use super::harness::*;
use uma_core::{SceneId::*, *};
use uma_engine::*;

fn story(size: Size) -> Counts {
    let mut s = Sim::new(size, ScenarioKind::Uaf, StoryReader, &[("chapters", 2)]);
    let mut flow = AutoStoryReadFlow::default();
    while s.n("chapters") > 0 {
        let skip = s.n("chapters") == 1;
        let a = flow.decide(s.scene(), false, Some(s.p(0)), skip.then(|| s.p(1)));
        s.tap(a, usize::from(skip), StoryReader, &[("chapters", -1)]);
    }
    let a = flow.decide(s.scene(), true, None, None);
    s.quiet(a, true, "story reader stopped");
    s.counts()
}
fn audit(size: Size) -> Counts {
    let mut s = Sim::new(size, ScenarioKind::Uaf, ClubMembers, &[]);
    let scope = ClubAuditScope { account: "a", club: "b", cn_day: 1 };
    let prior = [MemberFanDelta { member: "row-A".into(), fans: 1000, delta: None }];
    let mut flow = ClubFanAuditFlow::scoped(scope, Some((scope, &prior)));
    let swipe = s.world.swipe(true);
    let a = flow.decide(
        s.scene(),
        &[("row-A".into(), 1080)],
        Some(ScrollGesture {
            from: swipe.from,
            to: swipe.to,
            duration_ms: swipe.duration_ms,
        }),
        false,
    );
    s.scroll(a, true, ClubMembers);
    let a = flow.decide(s.scene(), &[("row-B".into(), 1300)], None, s.n("page") == 1);
    s.quiet(a, true, "audit complete");
    let rows: Vec<MemberFanDelta> = serde_json::from_str(&flow.to_json()).unwrap();
    assert_eq!(rows[0].delta, Some(80));
    assert_eq!(rows[1].delta, None);
    assert_eq!(
        flow.to_csv(),
        "member,fans,delta\r\n\"row-A\",1080,80\r\n\"row-B\",1300,\r\n"
    );
    s.counts()
}

pub fn run(size: Size) -> Counts {
    let mut total = story(size);
    total += audit(size);
    total
}
