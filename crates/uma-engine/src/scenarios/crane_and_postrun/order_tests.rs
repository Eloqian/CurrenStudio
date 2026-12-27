use super::*;
use crate::flow::Point;
use crate::{CommittedSnapshot, StateCommitter, runtime_tests::{proposal, screen}};
use uma_core::{AppConfig, SceneId, StateSource};
use uma_vision::OrderRow;

const OPEN: Point = (191, 787);
const PICK: Point = (614, 680);
const GO: Point = (520, 900);
const CANCEL: Point = (197, 900);
const ROW: Point = (150, 300);

fn card(price: OrderPrice) -> Page {
    Page::Card { open: Some(OPEN), price }
}

fn review(chosen: Option<&'static str>, pass: bool, go: bool) -> Page {
    Page::Review { chosen, pass, pick: Some(PICK), go: go.then_some(GO), cancel: CANCEL }
}

fn list(factor: &'static str, chosen: bool) -> Page {
    let rows = vec![OrderRow { factor, tap: ROW, chosen: Some(chosen) }];
    Page::List { rows, confirm: Some(GO), cancel: CANCEL }
}

struct Career {
    results: RunResults,
    game: CommittedSnapshot,
    config: AppConfig,
}

impl Career {
    fn new(wishes: &[&str]) -> Self {
        let mut config = AppConfig::default();
        config.factor_targets.order = wishes.iter().map(|&w| w.into()).collect();
        let mut committer = StateCommitter::new("test", StateSource::Vision);
        Self { results: RunResults::default(), game: committer.commit(proposal("run")).unwrap(), config }
    }

    /// The point tapped, Ok(None) for a wait, Err where the career ends as usual.
    fn see(&mut self, page: Page, now_ms: u64) -> Result<Option<Point>, ()> {
        let screen = screen(SceneId::SkillPurchase);
        let mut ctx = ScenarioContext::new(&self.game, &screen, &self.config, now_ms);
        ctx.skill_list.factor_order = Some(page);
        match self.results.order_factor(&ctx).ok_or(())? {
            ActionIntent::Tap { x, y, .. } => Ok(Some((x, y))),
            ActionIntent::Wait { .. } => Ok(None),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn the_pass_fixes_the_first_wish() {
    let mut career = Career::new(&["power", "long"]);
    assert_eq!(career.see(card(OrderPrice::Pass), 0), Ok(Some(OPEN)));
    assert_eq!(career.see(review(None, true, false), 1_000), Ok(Some(PICK)));
    assert_eq!(career.see(list("power", false), 2_000), Ok(Some(ROW)));
    assert_eq!(career.see(list("power", true), 3_000), Ok(Some(GO)));
    assert_eq!(career.see(review(Some("power"), true, true), 4_000), Ok(Some(GO)));
}

#[test]
fn a_name_that_cannot_be_read_does_not_reopen_the_list() {
    let mut career = Career::new(&["power"]);
    assert_eq!(career.see(list("power", true), 0), Ok(Some(GO)));
    assert_eq!(career.see(review(None, true, true), 1_000), Ok(Some(GO)));
    assert_eq!(career.see(review(Some("speed"), true, true), 2_000), Ok(Some(PICK)));
}

#[test]
fn jewels_are_never_spent() {
    let mut career = Career::new(&["power"]);
    assert_eq!(career.see(card(OrderPrice::Paid), 0), Ok(None));
    assert_eq!(career.see(card(OrderPrice::Paid), 2_000), Err(()));
    let mut career = Career::new(&["power"]);
    assert_eq!(career.see(review(Some("power"), false, true), 1_000), Ok(None));
    assert_eq!(career.see(review(Some("power"), false, true), 6_000), Ok(Some(CANCEL)));
    assert_eq!(career.see(card(OrderPrice::Pass), 7_000), Err(()), "given up for this career");
    career.game.identity.run_id = "next".into();
    assert_eq!(career.see(card(OrderPrice::Pass), 8_000), Ok(Some(OPEN)));
}

#[test]
fn a_ribbon_missed_in_one_picture_changes_nothing() {
    let mut career = Career::new(&["power"]);
    assert_eq!(career.see(card(OrderPrice::Paid), 0), Ok(None));
    assert_eq!(career.see(card(OrderPrice::Pass), 500), Ok(Some(OPEN)));
    assert_eq!(career.see(review(Some("power"), false, true), 1_000), Ok(None));
    assert_eq!(career.see(review(Some("power"), true, true), 1_500), Ok(Some(GO)));
}

#[test]
fn an_unread_price_holds_the_end_up_only_for_a_moment() {
    let mut career = Career::new(&["power"]);
    assert_eq!(career.see(card(OrderPrice::Unread), 0), Ok(None));
    assert_eq!(career.see(card(OrderPrice::Unread), 4_000), Ok(None));
    assert_eq!(career.see(card(OrderPrice::Unread), 5_000), Err(()));
}

#[test]
fn a_factor_that_takes_no_check_mark_gives_way_to_the_next() {
    let mut career = Career::new(&["long", "power"]);
    assert_eq!(career.see(list("long", false), 0), Ok(Some(ROW)));
    assert_eq!(career.see(list("long", false), 5_000), Ok(None));
    assert_eq!(career.see(list("power", false), 6_000), Ok(Some(ROW)));
    assert_eq!(career.see(list("power", true), 7_000), Ok(Some(GO)));
    // Neither can be chosen: back to the other card.
    let mut career = Career::new(&["long"]);
    assert_eq!(career.see(list("power", false), 0), Ok(None));
    assert_eq!(career.see(list("power", false), 5_000), Ok(None));
    assert_eq!(career.see(list("power", false), 6_000), Ok(Some(CANCEL)));
    assert_eq!(career.see(review(None, true, false), 7_000), Ok(Some(CANCEL)));
    assert_eq!(career.see(card(OrderPrice::Pass), 8_000), Err(()));
}

#[test]
fn the_question_for_a_missing_factor_goes_back_only_for_a_wish() {
    let question = || Page::NotFixed { go: Some(GO), cancel: CANCEL };
    assert_eq!(Career::new(&["power"]).see(question(), 0), Ok(Some(CANCEL)));
    assert_eq!(Career::new(&[]).see(question(), 0), Ok(Some(GO)), "a pass without a wish ends the career");
    let mut career = Career::new(&["power"]);
    assert_eq!(career.see(card(OrderPrice::Unread), 0), Ok(None));
    assert_eq!(career.see(card(OrderPrice::Unread), 5_000), Err(()));
    assert_eq!(career.see(question(), 6_000), Ok(Some(GO)), "given up, so no circle between the two");
}

#[test]
fn without_a_wish_the_career_ends_as_before() {
    let mut career = Career::new(&[]);
    for price in [OrderPrice::Pass, OrderPrice::Paid, OrderPrice::Unread] {
        assert_eq!(career.see(card(price), 0), Err(()));
    }
}
