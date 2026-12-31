//! The CN club room: a request goes through its dialogs, and only the game's own page proves it.
use super::*;
use ClubEvidence::*;

const HALL: C = C::Club(Member { active_request: None, cooldown_ms: None });
const MENU: C = C::Club(RequestMenu);

fn runner(request: bool, donate: bool) -> DailyRunner {
    DailyRunner::new(&DailyTaskConfig {
        club_shoes: true,
        club_request_shoes: request,
        club_request_shoe_type: Some(4),
        club_donate_shoe_types: if donate { vec![4] } else { vec![] },
        ..off()
    })
}

/// Shows the pages a second apart and returns the reasons of the taps made.
fn taps(r: &mut DailyRunner, start: u64, pages: &[&[C]]) -> Vec<String> {
    let mut made = Vec::new();
    for (i, page) in (0u64..).zip(pages) {
        if let A::Tap { reason, .. } = dispatch(r, start + i * 1000, obs(S::ClubHall), page) {
            made.push(reason.to_string());
        }
    }
    made
}

const LIST: &[C] = &[C::Club(RequestItem(3)), C::Club(RequestItem(4))];
const CONFIRM: &[C] = &[C::Club(ConfirmRequest(4))];
const OPEN: &[C] = &[C::Club(Requested(Some(4)))];
const ROOM: &[C] = &[HALL, MENU];

#[test]
fn a_posted_request_is_proven_by_the_open_request() {
    let mut r = runner(true, false);
    let made = taps(&mut r, 0, &[ROOM, LIST, CONFIRM, ROOM]);
    assert_eq!(made, ["open shoe request", "choose requested shoe", "post shoe request", "check posted request"]);
    assert_eq!(r.progress()[0].status, Status::Active);
    let made = taps(&mut r, 4000, &[OPEN, ROOM, ROOM]);
    assert_eq!(made.iter().filter(|m| m.contains("request")).collect::<Vec<_>>(), ["close open request"]);
    assert_eq!(r.progress()[0].status, Status::Completed);
}

#[test]
fn a_request_already_out_is_left_alone() {
    // The player may have asked for something that is not a shoe.
    let other: &[C] = &[C::Club(Requested(None))];
    for open in [OPEN, other] {
        let mut r = runner(true, false);
        let made = taps(&mut r, 0, &[ROOM, open, ROOM, ROOM]);
        assert_eq!(made.iter().filter(|m| m.contains("request")).collect::<Vec<_>>(), ["open shoe request", "close open request"]);
        assert_eq!(r.progress()[0].status, Status::Completed);
    }
}

#[test]
fn an_ended_request_is_closed_and_a_new_one_posted() {
    let mut r = runner(true, false);
    let made = taps(&mut r, 0, &[ROOM, &[C::Club(Ended)], ROOM, LIST, CONFIRM, ROOM, OPEN, ROOM, ROOM]);
    assert_eq!(made[..6], [
        "open shoe request", "close ended request", "open shoe request",
        "choose requested shoe", "post shoe request", "check posted request",
    ]);
    assert_eq!(r.progress()[0].status, Status::Completed);
}

#[test]
fn a_refused_request_is_closed_and_the_donations_go_on() {
    let refused: &[C] = &[C::Club(Refused)];
    let offer: &[C] = &[HALL, MENU, C::Club(Offer { shoe: 4, recipient: 7 }), C::Club(End)];
    let mut r = runner(true, true);
    let made = taps(&mut r, 0, &[
        ROOM, &[C::Club(Ended)], ROOM, refused, refused, offer,
        &[C::Club(ConfirmOffer { shoe: 4, held: 2 })], &[C::Club(Gave)], ROOM,
    ]);
    assert_eq!(made, [
        "open shoe request", "close ended request", "open shoe request", "close request notice",
        "open shoe donation", "donate shoes", "close donation notice",
    ]);
    assert_eq!(r.progress()[0].status, Status::Completed);
}

#[test]
fn a_refusal_after_posting_proves_the_posted_request() {
    let mut r = runner(true, false);
    r.set_mode(DailyMode::ThenCareer);
    let made = taps(&mut r, 0, &[ROOM, LIST, CONFIRM, ROOM, &[C::Club(Refused)], ROOM]);
    assert_eq!(made[3..5], ["check posted request", "close request notice"]);
    assert_eq!(r.progress()[0].status, Status::Completed);
    // Nothing is left open, so the settings can change and the day can end.
    assert!(r.reset_daily_progress());
}

#[test]
fn a_request_that_did_not_arrive_is_not_posted_again() {
    let mut r = runner(true, false);
    taps(&mut r, 0, &[ROOM, LIST, CONFIRM, ROOM]);
    assert!(taps(&mut r, 4000, &[LIST, LIST, LIST]).is_empty());
}

#[test]
fn only_the_configured_shoe_is_requested() {
    let other: &[C] = &[C::Club(ConfirmRequest(3))];
    assert!(taps(&mut runner(true, false), 0, &[&LIST[..1], other]).is_empty());
    assert!(taps(&mut runner(false, true), 0, &[LIST, CONFIRM]).is_empty());
}

#[test]
fn one_offer_is_donated_and_its_notice_closed() {
    let offer = C::Club(Offer { shoe: 4, recipient: 7 });
    let dialog = C::Club(ConfirmOffer { shoe: 4, held: 2 });
    let room: &[C] = &[HALL, offer];
    let mut r = runner(false, true);
    let made = taps(&mut r, 0, &[room, &[dialog], &[C::Club(Gave)], &[HALL, C::Club(Offer { shoe: 4, recipient: 8 })]]);
    assert_eq!(made[..3], ["open shoe donation", "donate shoes", "close donation notice"]);
    assert!(!made[3..].iter().any(|m| m.contains("donation")));
    assert_eq!(r.progress()[0].status, Status::Completed);
}

#[test]
fn a_read_page_without_a_request_to_give_to_is_done() {
    let other = C::Club(Offer { shoe: 3, recipient: 7 });
    let empty: &[C] = &[HALL, C::Club(End)];
    let mut r = runner(false, true);
    assert!(taps(&mut r, 0, &[&[HALL, other, C::Club(End)]]).is_empty());
    assert_eq!(r.progress()[0].status, Status::Completed);
    // The messages can come in after the room.
    let mut r = runner(false, true);
    assert!(taps(&mut r, 0, &[empty; 5]).is_empty());
    assert_eq!(r.progress()[0].status, Status::Active);
    taps(&mut r, 5000, &[empty]);
    assert_eq!(r.progress()[0].status, Status::Completed);
    let mut r = runner(false, true);
    let offer = C::Club(Offer { shoe: 4, recipient: 7 });
    assert_eq!(taps(&mut r, 0, &[empty, empty, &[HALL, offer, C::Club(End)]]), ["open shoe donation"]);
}

#[test]
fn a_shoe_without_a_pair_left_leaves_the_other_shoes() {
    let mut r = DailyRunner::new(&DailyTaskConfig { club_shoes: true, club_donate_shoe_types: vec![3, 4], ..off() });
    let offer = |shoe, recipient| C::Club(Offer { shoe, recipient });
    let room: &[C] = &[HALL, offer(4, 7), offer(4, 8), offer(3, 9), C::Club(End)];
    let dialog = |shoe, held| [C::Club(ConfirmOffer { shoe, held }), C::Club(CancelOffer)];
    let made = taps(&mut r, 0, &[room, &dialog(4, 0), &dialog(4, 0), room, &dialog(3, 2), &[C::Club(Gave)], room]);
    assert_eq!(made[..5], [
        "open shoe donation", "close empty donation", "open shoe donation", "donate shoes", "close donation notice",
    ]);
    assert_eq!(r.progress()[0].status, Status::Completed);
}

#[test]
fn an_unread_request_is_waited_for_and_then_given_up() {
    let mut r = runner(false, true);
    let fading: &[C] = &[HALL, C::Club(Unread)];
    assert!(taps(&mut r, 0, &[fading, fading]).is_empty());
    assert_eq!(r.progress()[0].status, Status::Active);
    taps(&mut r, 6000, &[fading]);
    assert!(matches!(r.progress()[0].status, Status::Deferred { .. }));
}

#[test]
fn switches_to_shoes_once_and_only_posts_the_configured_request() {
    let tab = &[C::Club(RequestShoesTab)];
    let mut r = runner(true, false);
    let made = taps(&mut r, 0, &[ROOM, tab, tab, LIST, CONFIRM, ROOM, tab, LIST]);
    assert_eq!(made, [
        "open shoe request", "show requestable shoes", "choose requested shoe",
        "post shoe request", "check posted request",
    ]);
    let mut off = runner(false, true);
    assert!(taps(&mut off, 0, &[tab, LIST, CONFIRM]).is_empty());
}
