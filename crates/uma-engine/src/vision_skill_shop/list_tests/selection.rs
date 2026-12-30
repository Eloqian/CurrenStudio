//! Reversible selections on the recorded 60-row list, before checkout.
use super::*;
use Fault::*;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault { Missed, Late, Darkened, ButtonLate, Obscured, SlightShift, WrongName, Unplaced, Partial(usize) }

#[test]
fn a_missed_plus_can_follow_its_quote_across_the_list_only_once() {
    for y in [950, 985, 465, 0] {
        check(y, Missed);
    }
    check(950, Late);
    check(0, Late);
}

#[test]
fn the_first_scanned_page_can_move_during_a_partial_final_visit() {
    for (row, shifted_y) in [(0, 530), (1, 520), (1, 465)] {
        check(shifted_y, Partial(row));
    }
}

#[test]
fn the_darkened_title_can_be_verified_by_its_list_position() {
    check(950, Darkened);
}

#[test]
fn points_can_change_before_the_button_reappears() {
    check(950, ButtonLate);
}

#[test]
fn an_obscured_row_can_be_read_at_a_different_height() {
    check(950, Obscured);
}

#[test]
fn a_small_shift_inside_the_readable_area_can_also_hide_the_title() {
    check(870, SlightShift);
}

#[test]
fn a_different_skill_at_the_right_price_is_not_the_receipt() {
    check(950, WrongName);
    check(950, Unplaced);
}

fn check(shift: i32, fault: Fault) {
    let mut prefs = wishes(&[(201212, 3)]);
    prefs.min_pt_to_buy = 0;
    prefs.must_buy_skill_ids = vec![201212];
    let mut g = super::opt_tests::vision_game(120);
    g.turn = 78;
    let (mut frame, mapper) = (blank_frame(1, 0).0, ViewportMapper::from_size(720, 1280).unwrap());
    (frame.width, frame.height, frame.bytes) = (720, 1280, vec![0; 720 * 1280 * 4].into());
    let late = !matches!(fault, Missed | Obscured | SlightShift | Partial(_));
    let ambiguous = matches!(fault, WrongName | Unplaced);
    let mut shop = Game::new(60, 120);
    let mut target = shop.rows.iter().position(|r| r.title == "追击").unwrap();
    if let Partial(row) = fault {
        shop.rows.swap(target, row);
        target = row;
    }
    let mut delayed = false;
    let mut ctrl = VisionSkillShopController::default();
    ctrl.observe_visit_phase(&g, SceneId::SkillPurchase, true, false);
    let (mut taps, mut drags, mut confirmed) = (0, 0, false);
    let mut first = None;
    for id in 1..220 {
        (frame.frame_id, frame.captured_at_ms) = (id, id * 1_000);
        let ctx = ShopContext { visit_phase: SkillVisitPhase::PostCareer, ..ShopContext::breeding_fixture() };
        let mut page = shop.page();
        let hidden = taps > 0 && matches!((fault, drags), (Obscured, 1) | (SlightShift, 0));
        if drags > 0 || hidden {
            let card = page.cards.iter_mut().find(|c| c.name_ocr == "追击");
            match fault {
                Darkened => card.unwrap().confidence = 0.87,
                ButtonLate if !delayed => {
                    page.confirm_tap = None;
                    delayed = true;
                }
                _ if hidden => {
                    let c = card.unwrap();
                    c.name_ocr.clear();
                    c.confidence = 0.0;
                }
                WrongName => card.unwrap().name_ocr = "危险回避".into(),
                Unplaced => {
                    card.unwrap().confidence = 0.87;
                    page.cards.retain(|c| c.name_ocr == "追击");
                }
                _ => {}
            }
        }
        let (act, progress) = ctrl.decide_with_track(&frame, &mapper, &g, id, &page, Some(catalog()), &prefs, false, ctx);
        ctrl.note_dispatched(id, &g, &act);
        if taps > 0 && !late { assert!(!progress, "only a confirmed selection advances the visit"); }
        match act {
            ActionIntent::Swipe { y1, y2, reason, .. } => {
                // Ignore opening scan drags until checkout falls back to the known rows.
                if matches!(fault, Partial(_)) && taps == 0 && reason == SCAN { continue; }
                shop.drag(y1, y2, &reason);
                if taps > 0 {
                    assert_eq!(reason, TARGET);
                    drags += 1;
                    if late && drags == 1 {
                        shop.cart.push(target);
                        shop.points -= shop.price(target);
                    }
                }
            }
            ActionIntent::Tap { reason, y, .. } if reason == "stage skill: 追击" => {
                assert_eq!(y, shop.y(target));
                assert!((535..945).contains(&y));
                taps += 1;
                if first.is_none() {
                    if matches!(fault, Partial(_)) {
                        assert!(ctrl.one_by_one && ctrl.incomplete_inventory && ctrl.list_end_px == 0);
                    }
                    first = Some(id);
                    shop.offset = if shift == 0 { 0 } else { shop.offset + y - shift };
                }
            }
            ActionIntent::Tap { reason, .. } if late && reason == "confirm vision skill purchase" => {
                confirmed = true;
                break;
            }
            ActionIntent::Wait { reason, .. } if ambiguous && reason.contains("rescan") => {
                assert_eq!(taps, 1);
                return;
            }
            ActionIntent::Wait { .. } => {}
            other => panic!("{other:?}"),
        }
        if first.is_some_and(|at| id >= at + 20) { break; }
    }
    assert!(!ambiguous);
    if fault == Obscured { assert_eq!(drags, 2); }
    if matches!(fault, SlightShift | Partial(_)) { assert_eq!(drags, 1); }
    assert!(drags > 0, "lost the row at {shift}");
    assert_eq!((taps, confirmed), if late { (1, true) } else { (2, false) }, "at {shift}");
}
