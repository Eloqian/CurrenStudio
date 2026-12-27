use super::*;
use uma_core::{Frame, PixelFormat, StageRect, ViewportMapper};
use uma_vision::{OcrTextBox, structural_screen::classify_modal_ocr};

fn label(text: &str, x: u32, y: u32) -> OcrTextBox {
    OcrTextBox {
        text: text.into(), confidence: 0.99,
        rect_px: StageRect { x, y, width: 38, height: 12 },
    }
}

fn panel() -> (Frame, ViewportMapper) {
    let mut pixels = [245_u8, 245, 245, 255].repeat(180 * 320);
    for y in 190..220 {
        for x in 100..168 {
            let i = (y * 180 + x) * 4;
            pixels[i..i + 4].copy_from_slice(&[100, 220, 30, 255]);
        }
    }
    let frame = Frame {
        frame_id: 2, width: 180, height: 320, format: PixelFormat::Rgba8,
        captured_at_ms: 25, bytes: pixels.into(),
    };
    (frame, ViewportMapper::from_size(180, 320).unwrap())
}

/// 24 December: the list was still on screen 0.35 s after the tap. It was sent back to
/// its start, and the question that then opened belonged to nobody.
#[test]
fn a_reroll_question_is_awaited_answered_once_and_asked_again_when_it_was_lost() {
    let mut run = Replay::new();
    taps(&run.result(&offer()), 210);
    waits(&run.result(&offer()));
    taps(&run.question(RerollCost::Unread), 510);
    waits(&run.question(RerollCost::Unread));
    // The old page can show for a moment. The next roll is known by its count.
    waits(&run.result(&offer()));
    let two = ObservedFactorScreen { reroll_remaining: Some(2), ..offer() };
    taps(&run.result(&two), 210);
    run.frame += PATIENCE;
    taps(&run.result(&two), 210);
    // The answer was lost.
    taps(&run.question(RerollCost::Unread), 510);
    run.frame += PATIENCE;
    taps(&run.question(RerollCost::Unread), 510);
    // The game was started again with the question open.
    run.step(SceneId::Home, None);
    taps(&run.result(&two), 210);
}

/// An offer without a count, in an event for example, goes on until the page takes it away.
#[test]
fn uncounted_free_rerolls_end_with_the_offer() {
    let mut run = Replay::new();
    let page = ObservedFactorScreen { reroll_remaining: None, ..offer() };
    for _ in 0..12 {
        taps(&run.result(&page), 210);
        taps(&run.question(RerollCost::Unread), 510);
        waits(&run.result(&page));
        run.frame += PATIENCE;
    }
    taps(&run.result(&ObservedFactorScreen { continue_tap: Some((9, 8)), ..Default::default() }), 9);
    taps(&run.result(&mk_roll(0, 3, (3, 3), ("medium", 1), &[])), 660);
}

/// 22 December: the page printed 0 TP under a ribbon nobody knew, and the session ended after a minute.
#[test]
fn an_offer_without_a_legible_price_is_settled_by_its_question() {
    use RerollCost::{NotTp, Tp, Unread};
    for (cost, taken) in [(Tp(0), true), (Tp(30), false), (NotTp, false), (Unread, false)] {
        let mut run = Replay::new();
        taps(&run.result(&unpriced(offer())), 210);
        if cost == Unread {
            waits(&run.question(cost));
            run.frame += PATIENCE;
        }
        taps(&run.question(cost), if taken { 510 } else { 200 });
        if !taken {
            waits(&run.question(cost));
            // Rerolls are over for this career, whatever the page still offers.
            taps(&run.result(&offer()), 360);
            run.game.identity.run_id = "next".into();
            taps(&run.result(&offer()), 210);
        }
    }
    let mut kept = Replay::new();
    kept.cfg.policy.allow_free_factor_reroll = false;
    taps(&kept.result(&unpriced(offer())), 360);
}

#[test]
fn a_reroll_takes_no_more_than_the_limit_of_the_player() {
    use RerollCost::{NotTp, Tp, Unread};
    for (limit, printed, asked, key) in [
        // The real question shows two balances. Unread, the price on the page counts.
        (30, 30, Unread, Some("tp-reroll-0-1-30")),
        (30, 30, Tp(30), Some("tp-reroll-0-1-30")),
        (40, 30, Tp(35), Some("tp-reroll-0-1-35")),
        (30, 30, Tp(35), None),
        (30, 30, NotTp, None),
        (30, 0, Tp(30), Some("tp-reroll-0-1-30")),
    ] {
        let mut run = Replay::for_tp(limit);
        taps(&run.result(&ObservedFactorScreen { reroll_tp: Some(printed), ..for_tp(offer()) }), 210);
        match (run.question(asked), key) {
            (ActionIntent::ConsumableTap { x: 510, consumable: uma_core::ConsumableKind::RerollFactor, action_key, .. }, Some(key)) =>
                assert_eq!(action_key, key),
            (left, None) => {
                taps(&left, 200);
                taps(&run.result(&for_tp(offer())), 360);
            }
            (other, _) => panic!("{limit} {printed} {asked:?}: {other:?}"),
        }
    }
    taps(&Replay::for_tp(29).result(&for_tp(offer())), 360);
    // Without a limit nothing is paid, whatever the page said before.
    let mut run = Replay::new();
    taps(&run.result(&for_tp(offer())), 360);
    let mut run = Replay::new();
    taps(&run.result(&offer()), 210);
    taps(&run.question(Tp(30)), 200);
    // Left open by an earlier session.
    taps(&Replay::for_tp(30).question(Tp(30)), 200);
}

#[test]
fn a_paid_reroll_is_proven_by_the_count_or_by_the_missing_offer() {
    let run = Replay::new();
    let page = screen(SceneId::FactorResult);
    for left in [1, 2] {
        let tx = crate::ConsumableTx {
            tx_id: 1, kind: uma_core::ConsumableKind::RerollFactor, action_key: format!("tp-reroll-0-{left}-30"),
            commit_seq: run.game.identity.commit_seq, state: crate::TxState::Dispatched, receipt_note: None,
        };
        let settled = |card: ObservedFactorScreen| {
            let c = ObservedControls { factor_screen: Some(card), ..Default::default() };
            crate::runtime_parity::state::matching_receipt(&tx, None, &c.as_flow_input(), &c, &run.game, &page).is_some()
        };
        let next = ObservedFactorScreen { continue_tap: Some((360, 1180)), ..Default::default() };
        assert_eq!((settled(mk_roll(0, 4, (3, 3), ("medium", 1), &[])), settled(next)), (left == 1, left == 1));
        assert_eq!(settled(offer()), left == 2);
        assert!(!settled(card()));
        assert!(!settled(ObservedFactorScreen { reroll_remaining: None, ..offer() }));
    }
}

#[test]
fn a_question_in_words_alone_is_answered_for_the_chosen_card() {
    let (f, m) = panel();
    let mut boxes = vec![label("确定因子", 65, 80), label("是否确定当前因子？", 65, 120),
        label("取消", 24, 200), label("确定", 112, 200)];
    let hit = classify_modal_ocr(&f, &m, &boxes);
    assert!(matches!(hit, Some(Modal::FactorConfirmAccept { .. })));
    assert!(uma_vision::universal_modal::factor_confirm_identity(&f, &m, &boxes).unwrap().is_empty());
    let question = ObservedControls {
        factor_modal: hit,
        factor_screen: Some(ObservedFactorScreen { unreadable_row: true, ..Default::default() }),
        ..Default::default()
    };
    for extra in ["重新获得因子", "消耗30训练值", "胡萝卜", "TP", "需要宝石"] {
        boxes.push(label(extra, 65, 149));
        assert!(classify_modal_ocr(&f, &m, &boxes).is_none(), "{extra}");
        boxes.pop();
    }
    for case in ["owned", "unowned", "different run"] {
        let mut run = Replay::new();
        if case != "unowned" {
            taps(&run.result(&card()), 360);
        }
        if case == "different run" {
            run.game.identity.run_id = "other".into();
        }
        taps(&run.show(SceneId::FactorConfirm, &question), if case == "owned" { 131 } else { 43 });
    }
}

fn layout() -> uma_vision::FactorResultLayout {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    let observer = crate::runtime_observer::DefaultFrameObserver::load_layouts_from_dir(&dir).unwrap();
    observer.layouts[&SceneId::FactorResult].rules.factor_result.clone().unwrap()
}

fn paint(f: &mut Frame, rect: [usize; 4], color: [u8; 4]) {
    let pixels = std::sync::Arc::make_mut(&mut f.bytes);
    let [left, top, right, bottom] = rect;
    for y in top..bottom {
        for x in left..right {
            let i = (y * f.width as usize + x) * 4;
            pixels[i..i + 4].copy_from_slice(&color);
        }
    }
}

#[test]
fn raw_price_strip_and_confirmation_distinguish_tp_and_carrots() {
    let (mut f, m) = panel();
    let layout = layout();
    let mut offer = vec![label("剩余2次", 28, 266), label("重新获得因子", 28, 283), label("0", 48, 303)];
    offer[2].rect_px.width = 11;
    let scan = |f: &Frame, boxes: &[OcrTextBox]| uma_vision::observe_factor_result(f, &m, &layout, boxes).unwrap();
    let empty = scan(&f, &offer);
    assert_eq!(empty.reroll_remaining, Some(2));
    assert!(empty.reroll_tp.is_none() && !empty.reroll_free);
    paint(&mut f, [34, 304, 44, 314], [100, 220, 30, 255]);
    let free = scan(&f, &offer);
    assert_eq!((free.reroll_tp, free.reroll_free), (Some(0), true));
    offer[2].text = "30".into();
    paint(&mut f, [34, 308, 44, 314], [250, 120, 35, 255]);
    let paid = scan(&f, &offer);
    assert_eq!((paid.reroll_tp, paid.reroll_carrots, paid.reroll_free), (None, Some(30), false));
    let mut modal = vec![label("重新获得因子确认", 65, 80), label("是否重新获得因子？", 65, 115),
        label("TP", 48, 145), label("30", 90, 145), label("取消", 24, 200), label("确定", 112, 200)];
    let cost = |modal: &[OcrTextBox]| match classify_modal_ocr(&f, &m, modal) {
        Some(Modal::FactorConfirmReroll { cost, .. }) => cost,
        other => panic!("{other:?}"),
    };
    assert_eq!(cost(&modal), RerollCost::Tp(30));
    modal[3].text = "0".into();
    assert_eq!(cost(&modal), RerollCost::Tp(0));
    modal[2].text = "胡萝卜".into();
    modal[3].text = "30".into();
    assert_eq!(cost(&modal), RerollCost::NotTp);
    modal[2].rect_px.y -= 20;
    assert_eq!(cost(&modal), RerollCost::NotTp);
}
