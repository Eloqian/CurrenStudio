use super::*;
use crate::StateCommitter;
use crate::runtime_tests::{proposal, screen};
use crate::scenarios::{LegacyFilterState, PrepFlow, PrepObservation};
use uma_core::{ActionIntent, AppConfig, SceneId, StateSource};

use crate::vision_prep::tests::b as ocr;

fn mk(w: u32, h: u32, rects: &[([f64; 4], [u8; 4])]) -> (Frame, ViewportMapper) {
    (
        crate::vision_prep::tests::mk(w, h, rects),
        ViewportMapper::from_size(w, h).unwrap(),
    )
}

#[test]
fn binds_filter_modal_roster_picker_and_summary() {
    let (w, h) = (720, 1280);
    let mut cfg = AppConfig::default();
    cfg.prep.legacy_self_filter.reset_before_apply = false;
    cfg.prep.legacy_self_filter.blue_stats = vec![LegacyBlueStat::Power];
    cfg.prep.legacy_friend_filter.reset_before_apply = false;
    cfg.prep.legacy_friend_filter.blue_stats = vec![LegacyBlueStat::Speed];
    let mut p = proposal("r-leg");
    p.source = StateSource::Vision;
    let game = StateCommitter::new("vm2", StateSource::Vision)
        .commit(p)
        .unwrap();
    let leg_scr = screen(SceneId::PrepLegacy);
    let mut filter_state = LegacyFilterState::default();
    let mut shown = None;

    // 1. Native filter modal with TopFactors section visible.
    let (f_mod, m_mod) = mk(
        w,
        h,
        &[
            ([0.67, 0.08, 0.80, 0.13], [100, 220, 30, 255]),
            ([0.60, 0.88, 0.88, 0.95], [100, 220, 30, 255]),
        ],
    );
    let mod_ctrl = ObservedControls {
        prep_ocr_boxes: vec![
            ocr("显示设置", [0.35, 0.03, 0.65, 0.07], w, h),
            ocr("基础能力", [0.10, 0.16, 0.30, 0.19], w, h),
            ocr("确定", [0.66, 0.90, 0.78, 0.94], w, h),
        ],
        ..Default::default()
    };
    let mut mod_ctx = ScenarioContext::new(&game, &leg_scr, &cfg, 0);
    bind_prep_legacy(&mut mod_ctx, &f_mod, &m_mod, &mod_ctrl, &mut shown, None);
    let modal = mod_ctx.prep.legacy_filter_modal.as_ref().unwrap();
    assert_eq!(modal.active_tab, Some(LegacyFilterTab::Filter));
    assert_eq!(modal.visible_section, Some(LegacyFilterSection::TopFactors));
    // Unverified reset button does NOT fall back to a blind coordinate.
    assert_eq!(modal.reset_button, None);
    assert!(modal.confirm_button.is_some());
    assert!(
        matches!(PrepFlow::decide_with_filter(SceneId::PrepLegacy, &cfg.prep, &mod_ctx.prep, 0, &mut filter_state), uma_core::ActionIntent::Tap { ref reason, .. } if reason == "toggle legacy blue factor")
    );

    // 2. The picker names its list by the green tab.
    let (f_pk, m_pk) = mk(
        w,
        h,
        &[
            ([0.55, 0.47, 0.93, 0.55], [100, 220, 30, 255]),
            ([0.65, 0.78, 0.88, 0.84], [248, 248, 248, 255]),
            ([0.02, 0.86, 0.20, 0.94], [248, 248, 248, 255]),
        ],
    );
    let pk_ctrl = ObservedControls {
        prep_ocr_boxes: vec![
            ocr("选择继承优俊少女", [0.25, 0.03, 0.75, 0.07], w, h),
            ocr("好友", [0.66, 0.49, 0.82, 0.53], w, h),
            ocr("筛选", [0.70, 0.80, 0.82, 0.83], w, h),
            ocr("返回", [0.06, 0.88, 0.16, 0.92], w, h),
        ],
        ..Default::default()
    };
    let mut pk_ctx = ScenarioContext::new(&game, &leg_scr, &cfg, 0);
    bind_prep_legacy(&mut pk_ctx, &f_pk, &m_pk, &pk_ctrl, &mut shown, None);
    assert_eq!(pk_ctx.prep.legacy_list, Some(LegacyList::Friend));
    assert!(pk_ctx.prep.legacy_filter_button.is_some() && pk_ctx.prep.legacy_back.is_some());
    assert!(pk_ctx.prep.legacy_summary.is_none());

    // The filter over it still belongs to that list.
    let mut mod_ctx2 = ScenarioContext::new(&game, &leg_scr, &cfg, 0);
    bind_prep_legacy(&mut mod_ctx2, &f_mod, &m_mod, &mod_ctrl, &mut shown, None);
    assert_eq!(
        mod_ctx2
            .prep
            .legacy_filter_modal
            .as_ref()
            .unwrap()
            .active_list,
        Some(LegacyList::Friend)
    );

    // 3. Summary screen confirms continue button cleanly when defaults apply.
    let sum_ctrl = ObservedControls {
        continue_button: Some((360, 1080)),
        ..Default::default()
    };
    let sum_cfg = AppConfig::default();
    let mut sum_ctx = ScenarioContext::new(&game, &leg_scr, &sum_cfg, 0);
    bind_prep_legacy(&mut sum_ctx, &f_pk, &m_pk, &sum_ctrl, &mut shown, None);
    assert_eq!(sum_ctx.prep.confirm_button, Some((360, 1080)));
}

const GREEN: [u8; 4] = [100, 220, 30, 255];
const DARK: [u8; 4] = [76, 40, 125, 255];

fn observe(
    cfg: &AppConfig,
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: Vec<OcrTextBox>,
    index: Option<&CardSignatureIndex>,
) -> PrepObservation {
    let game = StateCommitter::new("test", StateSource::Vision)
        .commit(proposal("legacy"))
        .unwrap();
    let screen = screen(SceneId::PrepLegacy);
    let mut ctx = ScenarioContext::new(&game, &screen, cfg, 0);
    let controls = ObservedControls {
        continue_button: crate::vision_prep::summary_button(frame, mapper, &boxes, &["继续"]),
        prep_ocr_boxes: boxes,
        ..Default::default()
    };
    bind_prep_legacy(&mut ctx, frame, mapper, &controls, &mut None, index);
    ctx.prep
}

fn tap_at(intent: &ActionIntent, expected: (i32, i32)) {
    assert!(
        matches!(intent, ActionIntent::Tap { x, y, .. } if (*x,*y) == expected),
        "{intent:?}"
    );
}

#[test]
fn cn_prefilled_summary_preserves_and_replaces_individual_slots() {
    for (w, h) in [(360, 640), (1080, 1920)] {
        let title = ocr("选择继承优俊少女", [0.12, 0.03, 0.88, 0.07], w, h);
        let left = ocr("更改", [0.18, 0.72, 0.32, 0.76], w, h);
        let right = ocr("更改", [0.68, 0.72, 0.82, 0.76], w, h);
        let next = ocr("继续", [0.66, 0.88, 0.78, 0.92], w, h);
        let targets = [center(&left), center(&right), center(&next)];
        let labels = vec![title, left, right, next];
        let cards = [
            ([0.57, 0.85, 0.90, 0.95], GREEN),
            ([0.14, 0.56, 0.25, 0.70], DARK),
            ([0.64, 0.56, 0.75, 0.70], DARK),
        ];
        let (frame, mapper) = mk(w, h, &cards);
        let mut cfg = AppConfig::default();
        cfg.prep.preserve_current_parents_and_deck = true;
        cfg.prep.legacy_self_filter.blue_stats = vec![LegacyBlueStat::Power];
        cfg.prep.legacy_friend_filter.blue_stats = vec![LegacyBlueStat::Speed];
        let bind = |cfg: &AppConfig, f: &Frame| observe(cfg, f, &mapper, labels.clone(), None);
        let decide = |cfg: &AppConfig, obs: &PrepObservation| {
            PrepFlow::decide(SceneId::PrepLegacy, &cfg.prep, obs, 0)
        };
        // With a kept setup the lit button is all that counts, whatever the portraits look like.
        for cards in [&cards[..], &cards[..1]] {
            tap_at(&decide(&cfg, &bind(&cfg, &mk(w, h, cards).0)), targets[2]);
        }
        let mut dark = cards;
        dark[0].1 = [91, 125, 13, 255];
        let intent = decide(&cfg, &bind(&cfg, &mk(w, h, &dark).0));
        assert!(matches!(&intent, ActionIntent::Stop { reason } if reason == "preserve setup: parent slot empty"), "{intent:?}");
        cfg.prep.preserve_current_parents_and_deck = false;
        let mut plus = cards.to_vec();
        plus.extend([
            ([0.69, 0.58, 0.81, 0.66], GREEN),
            ([0.735, 0.60, 0.765, 0.65], [255; 4]),
            ([0.71, 0.612, 0.79, 0.63], [255; 4]),
        ]);
        let (empty, _) = mk(w, h, &plus);
        assert_eq!(bind(&cfg, &empty).legacy_summary.unwrap().occupied, [true, false]);
        assert_eq!(bind(&cfg, &frame).legacy_summary.unwrap().occupied, [true; 2]);
        tap_at(&decide(&cfg, &bind(&cfg, &frame)), targets[0]);
        cfg.prep.legacy_self_filter = Default::default();
        tap_at(&decide(&cfg, &bind(&cfg, &frame)), targets[1]);
        cfg.prep.legacy_friend_filter = Default::default();
        tap_at(&decide(&cfg, &bind(&cfg, &frame)), targets[2]);
    }
}

fn trainee_index(
    frame: &Frame,
    mapper: &ViewportMapper,
    region: AnchoredRegion,
) -> CardSignatureIndex {
    CardSignatureIndex {
        side: uma_vision::CARD_SIG_SIDE,
        entries: vec![uma_vision::CardSignature {
            id: 100201,
            vector: uma_vision::CardSignature::from_region(frame, mapper, region).unwrap(),
        }],
        ..Default::default()
    }
}

/// A roster of fifteen portraits. A breeder's list can show the same trainee on every place.
#[test]
fn the_framed_portrait_is_the_proof_of_a_choice() {
    let (w, h) = (720, 1280);
    let grid = grid::ROSTER;
    let mut paints = vec![
        ([0.55, 0.47, 0.93, 0.55], GREEN),
        ([0.55, 0.85, 0.93, 0.97], GREEN),
    ];
    for row in 0..3 {
        for col in 0..5 {
            let [x, y, right, bottom] = grid.cell(row, col).corners;
            paints.push(([x, y, right, (y + bottom) / 2.0], DARK));
        }
    }
    let mut labels = vec![
        ocr("选择继承优俊少女", [0.15, 0.03, 0.85, 0.06], w, h),
        ocr("我的殿堂", [0.16, 0.49, 0.34, 0.53], w, h),
        ocr("好友", [0.66, 0.49, 0.82, 0.53], w, h),
        ocr("今日还可借用 3/5", [0.54, 0.39, 0.82, 0.44], w, h),
        ocr("决定", [0.64, 0.88, 0.77, 0.93], w, h),
    ];
    let (frame, mapper) = mk(w, h, &paints);
    let roster = observe(&AppConfig::default(), &frame, &mapper, labels.clone(), None);
    assert_eq!((roster.legacy_candidates.len(), roster.legacy_highlight), (15, None));
    assert_eq!((roster.legacy_list, roster.guest_allowance), (Some(LegacyList::Friend), Some(3)));
    assert!(roster.legacy_decide.is_some());
    labels.push(ocr("已选中", grid.cell(1, 4).corners, w, h));
    let framed = observe(&AppConfig::default(), &frame, &mapper, labels, None);
    assert_eq!(framed.legacy_highlight, Some(9));
}

#[test]
fn cn_quota_requires_an_unambiguous_remaining_count() {
    let label = |s| ocr(s, [0.10, 0.15, 0.40, 0.20], 720, 1280);
    for (text, expected) in [
        ("今日还可借用 0/5", Some(0)),
        ("剩余借用次数：4", Some(4)),
        ("3/5", None),
        ("技能 2/5", None),
    ] {
        assert_eq!(helpers::guest_allowance(&[label(text)]), expected);
    }
    assert_eq!(helpers::guest_allowance(&[label("剩余借用次数：3"), label("可借用次数 2/5")]), None);
}

/// 26 December: the list prints the count below its label, and the race points as 5/5.
#[test]
fn the_count_below_its_label_is_not_the_race_points() {
    let page = |count| [
        ocr("5/5", [0.755, 0.027, 0.800, 0.048], 720, 1280),
        ocr("今日剩余借用次数", [0.708, 0.292, 0.896, 0.305], 720, 1280),
        ocr(count, [0.751, 0.311, 0.850, 0.326], 720, 1280),
    ];
    assert_eq!(helpers::guest_allowance(&page("10/15")), Some(10));
    assert_eq!(helpers::guest_allowance(&page("0/15")), Some(0));
    assert_eq!(helpers::guest_allowance(&page("7,330")), None);
}

#[test]
fn cn_unique_subpicker_requires_a_selected_index_match_before_confirm() {
    let (w, h) = (720, 1280);
    let mut cfg = AppConfig::default();
    cfg.prep.legacy_self_filter.unique_trainee_id = Some(100201);
    let cell = grid::UNIQUE.cell(1, 3);
    let [x, y, right, bottom] = cell.corners;
    let (frame, mapper) = mk(
        w,
        h,
        &[
            ([x, y, (x + right) / 2.0, bottom], DARK),
            ([0.55, 0.85, 0.93, 0.97], GREEN),
        ],
    );
    let index = trainee_index(&frame, &mapper, cell);
    let mut labels = vec![
        ocr("选择固有技能因子", [0.20, 0.08, 0.80, 0.12], w, h),
        ocr("确定", [0.63, 0.89, 0.78, 0.93], w, h),
    ];
    for selected in [false, true] {
        if selected {
            labels.push(ocr("已选中", cell.corners, w, h));
        }
        let obs = observe(&cfg, &frame, &mapper, labels.clone(), Some(&index));
        let modal = obs.legacy_filter_modal.as_ref().unwrap();
        assert!(modal.unique_picker_open);
        assert_eq!(modal.unique_selected_trainee_id, selected.then_some(100201));
        let expected = if selected {
            modal.unique_picker_confirm_button
        } else {
            modal.unique_target_button
        };
        tap_at(
            &PrepFlow::decide(SceneId::PrepLegacy, &cfg.prep, &obs, 0),
            expected.unwrap(),
        );
    }
}

#[test]
fn cn_summary_with_reset_and_aptitude_rows_never_triggers_filter_modal() {
    let (w, h) = (720, 1280);
    let (frame, mapper) = mk(w, h, &[([0.30, 0.82, 0.70, 0.88], GREEN)]);
    let next = ocr("继续", [0.44, 0.83, 0.56, 0.87], w, h);
    let expected = center(&next);
    let boxes = vec![
        ocr("选择继承优俊少女", [0.03, 0.13, 0.27, 0.15], w, h),
        ocr("场地适应性", [0.07, 0.42, 0.21, 0.44], w, h),
        ocr("距离适应性", [0.07, 0.45, 0.21, 0.47], w, h),
        ocr("跑法适应性", [0.07, 0.47, 0.21, 0.49], w, h),
        ocr("第1人", [0.06, 0.51, 0.14, 0.53], w, h),
        ocr("第2人", [0.54, 0.51, 0.62, 0.53], w, h),
        ocr("重置", [0.25, 0.75, 0.32, 0.77], w, h),
        ocr("自动选择", [0.66, 0.75, 0.78, 0.77], w, h),
        next,
        ocr("因子一览", [0.79, 0.83, 0.93, 0.86], w, h),
    ];
    let cfg = AppConfig::default();
    let obs = observe(&cfg, &frame, &mapper, boxes, None);
    assert!(obs.legacy_filter_modal.is_none());
    assert!(obs.legacy_summary.is_some());
    tap_at(&PrepFlow::decide(SceneId::PrepLegacy, &cfg.prep, &obs, 0), expected);
}
