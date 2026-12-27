//! Local-only factor receipts and price evidence.
use super::*;
use uma_vision::RerollCost;

#[test]
#[ignore = "requires private CURREN_PRIVATE_CORPUS_DIR and CURREN_OCR_DLL/MODELS"]
fn the_real_reroll_question_shows_its_price_by_the_balance() {
    let native = load_frame_png(&corpus_root().join("vision_refs/factor_reroll_confirm.png")).unwrap();
    let frame = bilinear_resize(&native, 720, 1280);
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let mut reader = uma_vision::OcrEngine::load(
        &PathBuf::from(env::var_os("CURREN_OCR_DLL").unwrap()),
        &PathBuf::from(env::var_os("CURREN_OCR_MODELS").unwrap()),
    ).unwrap();
    let labels = reader.recognize(&frame).unwrap();
    assert_eq!(uma_vision::universal_modal::reroll_balance(&frame, &mapper, &reader), Some(0));
    let cost = |boxes: &[uma_vision::OcrTextBox]| match uma_vision::structural_screen::classify_modal_ocr(&frame, &mapper, boxes) {
        Some(uma_vision::UniversalScreenHit::FactorConfirmReroll { cost, .. }) => cost,
        other => panic!("{other:?}"),
    };
    // It prints no price. A line that names one counts.
    assert_eq!(cost(&labels), RerollCost::Unread);
    for (extra, read) in [("消耗30宝石", RerollCost::NotTp), ("训练值消耗30", RerollCost::Tp(30)), ("新的活动", RerollCost::Unread)] {
        let mut changed = labels.clone();
        changed.push(uma_vision::OcrTextBox {
            text: extra.into(), confidence: 0.75,
            rect_px: uma_core::StageRect { x: 280, y: 704, width: 120, height: 24 },
        });
        assert_eq!(cost(&changed), read, "{extra}");
    }
}

#[test]
#[ignore = "requires private CURREN_PRIVATE_CORPUS_DIR and CURREN_DATA_DIR"]
fn pass_reroll_verifies_unchanged_tp_on_both_pages() {
    let corpus = corpus_root();
    let pub_refs = uma_studio_root().join("resources/vision_refs");
    let refs_dir = corpus.join("vision_refs");
    let full = ocr_engine(&[uma_studio_root(), corpus]);
    full.load_vision_references_from_dir(&pub_refs).unwrap();
    let obs = DefaultFrameObserver::load_layouts_from_dir(&pub_refs).unwrap().attach(&full);
    let factor_native = load_frame_png(&refs_dir.join("factor_result.png")).expect("factor_result");
    let factor_down = bilinear_resize(&factor_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &factor_native), ("720x1280", &factor_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::FactorResult, "factor_result @ {tag}");
        let c = obs(frame, &mapper, true, SceneId::FactorResult);
        let f = c.factor_screen.as_ref().expect("factor_screen observed");
        assert_eq!((f.blue_stat, f.blue_stars), (Some(1), 2), "blue factor @ {tag}: {f:?}");
        assert_eq!((f.red_tag.as_deref(), f.red_stars), (Some("sprint"), 1), "red factor @ {tag}: {f:?}");
        assert_eq!(f.green_stars, 2, "green stars @ {tag}");
        assert_eq!(f.white_factors.len(), 5, "white factors @ {tag}: {:?}", f.white_factors);
        assert_eq!((f.reroll_remaining, f.reroll_tp, f.rerolled), (Some(3), Some(0), false), "reroll offer @ {tag}: {f:?}");
        assert!(f.reroll_tap.is_some() && f.confirm_tap.is_some(), "factor taps @ {tag}: {f:?}");
    }
    let rc_native = load_frame_png(&refs_dir.join("factor_reroll_confirm.png")).expect("reroll_confirm");
    let rc_down = bilinear_resize(&rc_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &rc_native), ("720x1280", &rc_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::FactorConfirm, "reroll_confirm @ {tag}");
        let c = obs(frame, &mapper, true, SceneId::FactorConfirm);
        assert!(c.continue_button.is_none(), "reroll leaked into generic confirmation @ {tag}");
        assert!(matches!(c.factor_modal, Some(uma_vision::UniversalScreenHit::FactorConfirmReroll { cost: RerollCost::Tp(0), .. })), "pass verification @ {tag}: {:?}", c.factor_modal);
        let mut cropped = frame.clone();
        let bytes = Arc::make_mut(&mut cropped.bytes);
        let k = frame.width as usize / 720;
        for y in 664*k..703*k {
            let offset = (y * frame.width as usize + 438*k) * 4;
            bytes[offset..offset + 81*k*4].fill(248);
        }
        let unread = obs(&cropped, &mapper, true, SceneId::FactorConfirm);
        assert!(matches!(unread.factor_modal, Some(uma_vision::UniversalScreenHit::FactorConfirmReroll { cost: RerollCost::Unread, .. }))
            && unread.continue_button.is_none(), "unreadable TP @ {tag}");
    }
    let rr_native = load_frame_png(&refs_dir.join("factor_reroll_result.png")).expect("reroll_result");
    let rr_down = bilinear_resize(&rr_native, 720, 1280);
    for (tag, frame) in [("2160x3840", &rr_native), ("720x1280", &rr_down)] {
        let mapper = ViewportMapper::from_size(frame.width, frame.height).expect("mapper");
        assert_eq!(full.recognize_frame(frame, &mapper), SceneId::FactorResult, "reroll_result @ {tag}");
        let f = obs(frame, &mapper, true, SceneId::FactorResult).factor_screen.expect("reroll factor_screen");
        assert_eq!((f.blue_stat, f.blue_stars, f.red_tag.as_deref(), f.red_stars, f.green_stars, f.white_factors.len()), (Some(0), 2, Some("medium"), 2, 1, 5), "reroll rows @ {tag}: {f:?}");
        assert_eq!((f.reroll_remaining, f.reroll_tp, f.reroll_tap.is_some(), f.confirm_tap.is_some(), f.rerolled), (Some(2), Some(0), true, true, true), "reroll offer @ {tag}: {f:?}");
    }
}
