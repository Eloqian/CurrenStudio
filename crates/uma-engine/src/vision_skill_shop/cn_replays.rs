//! Local screenshots stay outside the source tree.
use super::*;
use std::{env, path::PathBuf};
use uma_vision::{OcrEngine, skill_scan::SkillReview};

struct Fixtures {
    dir: PathBuf,
    layout: SkillShopLayout,
    catalog: GameCatalog,
    ocr: OcrEngine,
}

#[test]
#[ignore = "requires native 720×1280 CN frames in CURREN_NATIVE_DIR and CURREN_DATA_DIR"]
fn native_cn_grade_is_read_from_strokes_even_when_ocr_drops_it() {
    let mut data = Fixtures::load("CURREN_NATIVE_DIR");
    // Column and row are zero based. The two versions of winter and of
    // short-distance corner have identical stems and different skill IDs.
    type Cell = (u32, u32, u32);
    let samples: &[(&str, &[Cell])] = &[
        ("veteran-2", &[(0, 5, 200971), (1, 6, 201242)]),
        ("suzuka-native", &[(0, 2, 200352), (0, 6, 201522)]),
        ("veteran-3", &[(1, 1, 200012), (0, 2, 200201), (0, 3, 200342),
                         (1, 4, 200972), (0, 6, 201312), (1, 6, 201322)]),
        ("veteran-4", &[(1, 1, 200152), (0, 2, 200202), (0, 5, 201101),
                         (1, 5, 201111), (1, 6, 201522)]),
        ("veteran-5", &[(0, 2, 202202), (0, 6, 201101), (1, 6, 201111)]),
        ("veteran-6", &[(1, 2, 200012)]),
    ];
    let mut misses = Vec::new();
    for &(file, lines) in samples {
        let (frame, _, boxes) = data.read(file);
        assert_eq!((frame.width, frame.height), (720, 1280));
        let index = data.layout.title_index.as_deref().unwrap();
        for &(col, row, id) in lines {
            let band = uma_core::StageRect { x: 72 + col * 335, y: 620 + row * 74, width: 200, height: 36 };
            let read = |boxes: &[OcrTextBox]| {
                let (label, confidence) = uma_vision::skill_scan::read_skill_title(
                    &frame, band, boxes, Some(&data.ocr), Some(index),
                )?;
                let peers = data.catalog.exact_skill_peers(&label);
                let [only] = peers.as_slice() else { return None };
                (confidence >= 0.90).then_some(only.id)
            };
            let actual = read(&boxes);
            if actual != Some(id) {
                misses.push((file, col, row, id, actual));
            }
            if id == 200971 {
                assert_eq!(index.recognize(&frame, band), Some("短距离弯道"));
                assert_eq!(read(&[]), Some(id), "no text detector hit");
                let mut hit = boxes.iter().find(|b| b.centered_in(band)).unwrap().clone();
                hit.text = "短跑".into();
                hit.confidence = 0.45;
                assert_eq!(read(std::slice::from_ref(&hit)), Some(id), "weak detector hit");
                hit.text = "短距离弯道".into();
                hit.confidence = 0.99;
                assert_eq!(read(&[hit.clone()]), Some(id), "missing grade");
                let mut stem = hit.clone();
                stem.rect_px.width = 88;
                let glyph = OcrTextBox {
                    text: "◎".into(),
                    confidence: 0.98,
                    rect_px: uma_core::StageRect { x: 164, y: 1000, width: 17, height: 17 },
                };
                assert_eq!(read(&[glyph, stem]), Some(id), "two boxes in reverse order");
                let mut incorrect = hit.clone();
                incorrect.text = "长距离弯道◎".into();
                assert_eq!(read(&[incorrect]), None, "high-scoring conflicting stem");
                hit.text.push('○');
                assert_eq!(read(std::slice::from_ref(&hit)), None, "contradictory grade");
                let mut clipped = frame.clone();
                let pixels = std::sync::Arc::make_mut(&mut clipped.bytes);
                for y in 1004..1013 {
                    // Cover half the inner ring, leaving the outer contour.
                    let off = (y * 720 + 169) * 4;
                    pixels[off..off + 3 * 4].fill(238);
                }
                assert!(uma_vision::skill_scan::read_skill_title(
                    &clipped, band, &[hit], Some(&data.ocr), Some(index),
                ).is_none(), "incomplete inner circle must not authorize a single circle");
            }
        }
    }
    assert!(misses.is_empty(), "{misses:?}");
    assert!(data.catalog.find_skill_by_ocr("阪神赛场", true).is_none());
    for (title, id) in [("毫不迷茫", 202822), ("坚定一心", 202821), ("阪神赛场×", 200053)] {
        assert_eq!(data.catalog.find_skill_by_ocr(title, true).unwrap().id, id);
    }
}

impl Fixtures {
    fn load(key: &str) -> Self {
        let data = PathBuf::from(env::var_os("CURREN_DATA_DIR").unwrap());
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
        let mut observer = crate::DefaultFrameObserver::load_layouts_from_dir(&root).unwrap();
        let layout = observer.layouts.remove(&SceneId::SkillPurchase).unwrap().skill_shop.unwrap();
        assert!(layout.title_index.is_some());
        Self {
            dir: PathBuf::from(env::var_os(key).unwrap()),
            layout,
            catalog: uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap().catalog,
            ocr: OcrEngine::load(&data.join("sidecars/onnxruntime.dll"), &data.join("ocr")).unwrap(),
        }
    }

    fn read(&mut self, name: &str) -> (Frame, ViewportMapper, Vec<OcrTextBox>) {
        let f = uma_device::load_frame_png(&self.dir.join(format!("{name}.png"))).unwrap();
        let m = ViewportMapper::from_size(f.width, f.height).unwrap();
        let boxes = self.ocr.recognize(&f).unwrap();
        (f, m, boxes)
    }

    fn shop(&mut self, name: &str) -> (Frame, ViewportMapper, ObservedSkillShop) {
        let (f, m, boxes) = self.read(name);
        let shop =
            uma_vision::observe_skill_shop_with_ocr(&f, &m, &self.layout, &boxes, Some(&self.ocr)).expect(name);
        (f, m, shop)
    }

    fn review(&mut self, name: &str) -> SkillReview {
        let (f, m, boxes) = self.read(name);
        uma_vision::skill_scan::observe_skill_review(
            &f, &m, &boxes, Some(&self.ocr), self.layout.title_index.as_deref(),
        ).expect(name)
    }
}

#[test]
#[ignore = "requires private CURREN_REPLAY_DIR and CURREN_DATA_DIR"]
fn cn_overscroll_keeps_last_verified_page_until_overlap_returns() {
    let mut data = Fixtures::load("CURREN_REPLAY_DIR");
    let (prev, m, prior) = data.shop("shop-live13/00315");
    let (far, _, gap) = data.shop("t67-unmeasured");
    let (near, _, overlap) = data.shop("shop-02/14");
    let mut ctrl = VisionSkillShopController {
        pending_scroll: Some(ScanAnchor {
            frame: prev.clone(),
            thumb: prior.scrollbar.thumb_y_norm,
            returning_from: None, travel_px: None,
        }),
        ..Default::default()
    };
    assert!(matches!(ctrl.eval_scroll(&far, &m, &gap), Ok(ScanMotion::Backtrack)));
    assert!(matches!(ctrl.eval_scroll(&far, &m, &gap), Ok(ScanMotion::Settling)));
    assert_eq!(ctrl.scan_offset_px, 0);
    assert!(matches!(ctrl.eval_scroll(&prev, &m, &prior), Ok(ScanMotion::Restored)));
    assert_eq!(ctrl.scan_offset_px, 0);
    ctrl.pending_scroll = Some(ScanAnchor {
        frame: prev,
        thumb: prior.scrollbar.thumb_y_norm,
        returning_from: None, travel_px: None,
    });
    assert!(matches!(ctrl.eval_scroll(&far, &m, &gap), Ok(ScanMotion::Backtrack)));
    assert!(matches!(
        ctrl.eval_scroll(&near, &m, &overlap),
        Ok(ScanMotion::Ready { moved: true })
    ));
    assert!(ctrl.pending_scroll.is_none() && ctrl.scan_offset_px > 0);
}

#[test]
#[ignore = "requires private CURREN_SHOP_DIR and CURREN_DATA_DIR"]
fn replay_shop_pages() {
    let mut data = Fixtures::load("CURREN_SHOP_DIR");
    let mut ctrl = VisionSkillShopController::default();
    let g = vision_game(2680);
    let prefs = SkillPrefConfig {
        skip_unknown_skills: true,
        ..Default::default()
    };
    ctrl.sync_scene(g.scene, &g.identity, g.turn);
    for n in 0..=34 {
        let (mut frame, m, shop) = data.shop(&format!("{n:02}"));
        frame.frame_id = n + 1;
        assert_eq!(
            (shop.scrollbar.at_top, shop.scrollbar.at_bottom),
            (n == 0, n == 34),
            "page {n}"
        );
        let (intent, _) = ctrl.decide(&frame, &m, &g, n + 1, &shop, Some(&data.catalog), &prefs, false);
        if n == 34 {
            assert!(!matches!(intent, ActionIntent::Stop { .. }), "{intent:?}");
            break;
        }
        assert!(
            matches!(&intent, ActionIntent::Swipe { reason, .. } if reason == "scan skill shop page"),
            "page {n}: {intent:?}"
        );
        ctrl.note_dispatched(n + 1, &g, &intent);
    }
    // In screen order, checked against the complete rows across the 35 captures.
    // Neighbouring offers can have identical prices and different identities.
    let quotes = [
        (900201, 160), (900051, 180), (910531, 120), (202051, 180), (200012, 63),
        (200022, 90), (200042, 72), (200132, 81), (200162, 54), (200182, 81),
        (200332, 108), (200352, 110), (200362, 119), (200381, 272), (200382, 136),
        (200431, 252), (200432, 112), (200452, 84), (200542, 117), (200551, 288),
        (200552, 108), (200652, 128), (200672, 144), (200712, 160), (200722, 104),
        (200732, 128), (200992, 104), (201032, 90), (201102, 60), (201122, 88),
        (201522, 99), (201591, 96), (201651, 128), (202092, 144), (202132, 104),
        (202172, 102), (202562, 144), (202662, 108), (202792, 128), (202862, 108),
        (210272, 130), (210292, 160),
    ];
    assert_eq!(ctrl.scanned.len(), quotes.len() + 1);
    let unique = &ctrl.scanned[0].offer;
    assert!(unique.acquired && !unique.buyable_now && unique.cost.is_none());
    assert_eq!(data.catalog.acquired_title(&unique.name_ocr).map(|s| s.id), Some(100021));
    for (n, (id, price)) in quotes.into_iter().enumerate() {
        let row = &ctrl.scanned[n + 1].offer;
        let skill = data.catalog.find_skill_by_ocr(&row.name_ocr, true)
            .unwrap_or_else(|| panic!("unverified row {}: {row:?}", n + 1));
        assert_eq!((skill.id, row.cost, row.acquired),
            (id, Some(price), false), "row {}: {row:?}", n + 1);
        if skill.name.ends_with(['○', '◎']) {
            assert_eq!(row.name_ocr, skill.name);
        }
    }
}

#[test]
#[ignore = "requires private CURREN_REPLAY_DIR and CURREN_DATA_DIR"]
fn cn_review_includes_quoted_predecessors_once() {
    let mut data = Fixtures::load("CURREN_REPLAY_DIR");
    let mut ctrl = VisionSkillShopController {
        batch_opening_sp: Some(2680),
        staged: [
            (200012, 63),
            (200332, 108),
            (200362, 119),
            (200381, 272),
            (200431, 252),
            (200542, 117),
            (200551, 288),
            (200652, 128),
            (201522, 99),
            (201591, 96),
            (201651, 128),
            (202172, 102),
            (202792, 128),
            (202862, 108),
            (210272, 130),
        ]
        .into(),
        ..Default::default()
    };
    ctrl.target_quotes.clone_from(&ctrl.staged);
    for i in 0..=16 {
        let (frame, m, shop) = data.shop(&format!("shop-02/{i:02}"));
        ctrl.eval_scroll(&frame, &m, &shop).unwrap();
        ctrl.upsert_visible(&shop, frame.height, Some(&data.catalog))
            .unwrap();
        ctrl.pending_scroll = Some(ScanAnchor {
            frame,
            thumb: shop.scrollbar.thumb_y_norm,
            returning_from: None, travel_px: None,
        });
    }
    let g = vision_game(2680);
    let mut payments = 0;
    for n in 0..=7 {
        let page = data.review(&format!("checkout-16-full/{n:02}"));
        assert_eq!((page.top, page.bottom), (n == 0, n == 7));
        let controls = ObservedControls {
            skill_modal: Some(SkillModal::Review(page)),
            ..Default::default()
        };
        let intent = ctrl.confirm_batch(&g, &controls, Some(&data.catalog), (10, 10));
        match intent {
            ActionIntent::Swipe { .. } if n < 7 => {}
            ActionIntent::ConsumableTap { action_key, .. } if n == 7 => {
                assert_eq!(expected_skill_sp(&action_key), Some(542));
                payments += 1;
            }
            _ => panic!("unexpected page {n}: {intent:?}"),
        }
    }
    assert_eq!(ctrl.reviewed_ids.len(), 18);
    assert_eq!(payments, 1);
}

#[test]
#[ignore = "requires CURREN_REPLAY_DIR and CURREN_DATA_DIR"]
fn cn_quoted_cart_reads_the_reversible_acquired_marker() {
    let mut data = Fixtures::load("CURREN_REPLAY_DIR");
    let mut ctrl = VisionSkillShopController {
        batch_opening_sp: Some(2680),
        ..Default::default()
    };
    let step = PurchaseStep {
        skill_id: 210272,
        cost: 130,
    };
    for (name, staged) in [("t67-bottom", false), ("t67-first-stage", true)] {
        let (f, m, shop) = data.shop(name);
        assert_eq!(
            uma_vision::skill_scan::empty_skill_cart(&f, &m, &data.layout.confirm_button),
            !staged
        );
        assert_eq!(
            ctrl.stage_observed(&step, &shop, Some(&data.catalog), 1280),
            staged,
            "{shop:?}"
        );
    }
    let (_, _, shop) = data.shop("t67-runner");
    ctrl.batch_opening_sp = Some(1743);
    let gold = PurchaseStep {
        skill_id: 200551,
        cost: 288,
    };
    assert!(ctrl.stage_observed(&gold, &shop, Some(&data.catalog), 1280), "{shop:?}");
    let lower = PurchaseStep {
        skill_id: 200552,
        cost: 108,
    };
    assert!(!ctrl.stage_observed(&lower, &shop, Some(&data.catalog), 1280));

    let (_, _, mut shop) = data.shop("t67-single-ring");
    ctrl.batch_opening_sp = Some(2680);
    let circle = PurchaseStep {
        skill_id: 200012,
        cost: 63,
    };
    assert!(ctrl.stage_observed(&circle, &shop, Some(&data.catalog), 1280), "{shop:?}");
    shop.cards.iter_mut().for_each(|c| c.minus_tap = None);
    assert!(!ctrl.stage_observed(&circle, &shop, Some(&data.catalog), 1280));

    let (_, _, shop) = data.shop("t67-r14-stage");
    ctrl.batch_opening_sp = Some(1988);
    let lead = PurchaseStep {
        skill_id: 201522,
        cost: 99,
    };
    assert!(ctrl.stage_observed(&lead, &shop, Some(&data.catalog), 1280), "{shop:?}");
    let (_, _, shop) = data.shop("t67-r15-peek");
    ctrl.batch_opening_sp = Some(713);
    let corner = PurchaseStep {
        skill_id: 200332,
        cost: 108,
    };
    assert!(ctrl.stage_observed(&corner, &shop, Some(&data.catalog), 1280), "{shop:?}");
}

#[test]
#[ignore = "requires CURREN_REPLAY_DIR and CURREN_DATA_DIR"]
fn cn_review_never_skips_an_unexpected_card_of_a_different_color() {
    let mut data = Fixtures::load("CURREN_REPLAY_DIR");
    let (mut frame, mapper, _) = data.read("t67-gold-ring-modal");
    let (extra, _, _) = data.read("t67-single-confirm");
    // Insert the third physical card between two approved titles. Keep the
    // title and icon intact, changing only the color of its empty right edge.
    let scale = frame.width as usize / 720;
    let stride = frame.width as usize * 4;
    let step = 181 * scale * stride;
    let start = 300 * scale * stride;
    let src = 118 * scale * stride;
    let pixels = std::sync::Arc::make_mut(&mut frame.bytes);
    pixels.copy_within(start..start + step, start + step);
    pixels[start..start + step].copy_from_slice(&extra.bytes[src..src + step]);
    for y in 307 * scale..473 * scale {
        for x in 621 * scale..678 * scale {
            let offset = y * stride + x * 4;
            pixels[offset..offset + 3].copy_from_slice(&[249, 187, 205]);
        }
    }
    let boxes = data.ocr.recognize(&frame).unwrap();
    let review = |labels: &[OcrTextBox]| uma_vision::skill_scan::observe_skill_review(
        &frame, &mapper, labels, Some(&data.ocr), data.layout.title_index.as_deref(),
    );
    let page = review(&boxes).expect("all three physical cards");
    assert_eq!(page.titles, ["大差距领跑", "海之庇佑", "顺时针○"]);
    let mut ctrl = VisionSkillShopController {
        staged: [(202051, 180), (200012, 63)].into(),
        batch_opening_sp: Some(2680),
        ..Default::default()
    };
    ctrl.target_quotes.clone_from(&ctrl.staged);
    let controls = ObservedControls { skill_modal: Some(SkillModal::Review(page)), ..Default::default() };
    let action = ctrl.confirm_batch(&vision_game(2680), &controls, Some(&data.catalog), (10, 10));
    assert!(matches!(action, ActionIntent::Stop { .. }), "{action:?}");
    assert!(ctrl.reviewed_ids.is_empty());
}

#[test]
#[ignore = "requires CURREN_REPLAY_DIR and CURREN_DATA_DIR"]
fn cn_review_replays_one_and_two_pages() {
    let mut data = Fixtures::load("CURREN_REPLAY_DIR");
    let mut read = |name: &str| {
        let page = data.review(&format!("t67-{name}"));
        ObservedControls {
            skill_modal: Some(SkillModal::Review(page)),
            ..Default::default()
        }
    };
    let mut ctrl = VisionSkillShopController {
        staged: [(210272, 130)].into(),
        batch_opening_sp: Some(2680),
        ..Default::default()
    };
    ctrl.target_quotes.clone_from(&ctrl.staged);
    let g = vision_game(2680);
    let single = read("single-confirm");
    let top = read("multi-confirm");
    let end = read("multi-bottom");
    let gold = read("gold-ring-modal");
    let near = read("r18-outcome");
    let bottom = read("r18-final-review");
    assert!(matches!(near.skill_modal, Some(SkillModal::Review(page))
        if !page.bottom && page.titles.last().unwrap() == "急速起步"));
    assert!(matches!(bottom.skill_modal, Some(SkillModal::Review(page))
        if page.bottom && page.titles.last().unwrap() == "海之庇佑"));
    assert!(matches!(gold.skill_modal, Some(SkillModal::Review(page))
        if page.top && page.bottom && page.titles == ["大差距领跑", "顺时针○"]));
    let Some(SkillModal::Review(single_page)) = &single.skill_modal else {
        panic!()
    };
    for (titles, summary) in [
        (vec!["海之庇佑"], Some((2680, 2500))),
        (vec!["背负信念"], Some((2680, 2550))),
        (vec!["海之庇佑", "海之庇佑"], None),
        (vec![], None),
    ] {
        let mut bad = single_page.clone();
        bad.titles = titles.into_iter().map(str::to_owned).collect();
        bad.balance = summary;
        let bad = ObservedControls {
            skill_modal: Some(SkillModal::Review(bad)),
            ..Default::default()
        };
        assert!(matches!(
            ctrl.confirm_batch(&g, &bad, Some(&data.catalog), (30, 45)),
            ActionIntent::Stop { .. }
        ));
        assert!(ctrl.reviewed_ids.is_empty());
    }
    assert!(matches!(
        ctrl.confirm_batch(&g, &single, Some(&data.catalog), (30, 45)),
        ActionIntent::ConsumableTap { .. }
    ));
    ctrl.reviewed_ids.clear();
    ctrl.staged.extend([
        (200652, 128),
        (201591, 96),
        (201651, 128),
        (202172, 102),
        (202792, 128),
        (202862, 108),
    ]);
    ctrl.target_quotes.clone_from(&ctrl.staged);
    assert!(matches!(
        ctrl.confirm_batch(&g, &end, Some(&data.catalog), (30, 45)),
        ActionIntent::Wait { .. }
    ));
    assert!(matches!(
        ctrl.confirm_batch(&g, &top, Some(&data.catalog), (30, 45)),
        ActionIntent::Swipe { .. }
    ));
    assert!(matches!(
        ctrl.confirm_batch(&g, &top, Some(&data.catalog), (30, 45)),
        ActionIntent::Wait { .. }
    ));
    assert!(matches!(
        ctrl.confirm_batch(&g, &end, Some(&data.catalog), (30, 45)),
        ActionIntent::ConsumableTap { .. }
    ));
}

#[test]
#[ignore = "requires private CURREN_CAREER_FRAMES and CURREN_DATA_DIR"]
fn a_recorded_career_visit_reads_every_row_and_every_cart_item() {
    let mut data = Fixtures::load("CURREN_CAREER_FRAMES");
    let mut names: Vec<_> = std::fs::read_dir(&data.dir).unwrap()
        .map(|f| f.unwrap().path().file_stem().unwrap().to_str().unwrap().to_owned()).collect();
    names.sort();
    let part = |from, to| names.iter().filter(|n| (from..=to).contains(&n.as_str())).cloned().collect::<Vec<_>>();
    let mut ctrl = VisionSkillShopController::default();
    for name in part("105907-863", "110001-905") {
        let (frame, m, shop) = data.shop(&name);
        ctrl.eval_scroll(&frame, &m, &shop).unwrap_or_else(|e| panic!("{name}: {e}"));
        ctrl.upsert_visible(&shop, frame.height, Some(&data.catalog)).unwrap();
        ctrl.pending_scroll = Some(ScanAnchor { frame, thumb: shop.scrollbar.thumb_y_norm, returning_from: None, travel_px: None });
        assert_eq!(shop.scrollbar.at_bottom, name == "110001-905");
    }
    let unread: Vec<_> = ctrl.scanned.iter().enumerate()
        .filter(|(_, r)| data.catalog.find_skill_by_ocr(&r.offer.name_ocr, true).is_none() || r.offer.cost.is_none())
        .map(|(i, r)| (i, r.offer.clone())).collect();
    // Only the first row, cut on the first recorded picture, has no name.
    assert_eq!((ctrl.scanned.len(), unread.len(), unread[0].0), (51, 1, 0), "{unread:?}");
    // The name that lost its first glyph while the cart was filled.
    let (_, _, shop) = data.shop("110010-910");
    assert!(shop.cards.iter().any(|c| c.name_ocr == "一心向前" && c.cost == Some(104)), "{shop:?}");
    for name in part("110119-962", "110134-973") {
        let page = data.review(&name);
        for title in &page.titles {
            assert_eq!(data.catalog.exact_skill_peers(title).iter().filter(|s| s.cost > 0).count(), 1, "{name}: {title}");
        }
    }
}
