use std::sync::Arc;

use uma_core::{AnchorZone, Frame, PixelFormat, SceneId, StageRect, UafSportColor, ViewportMapper};

use super::*;
use crate::HsvRange;

fn solid(w: u32, h: u32, rgb: [u8; 3]) -> Frame {
    let mut bytes = vec![0u8; (w * h * 4) as usize];
    let (chunks, _) = bytes.as_chunks_mut::<4>();
    for px in chunks {
        px[0] = rgb[0];
        px[1] = rgb[1];
        px[2] = rgb[2];
        px[3] = 255;
    }
    Frame {
        frame_id: 1,
        width: w,
        height: h,
        format: PixelFormat::Rgba8,
        captured_at_ms: 100,
        bytes: Arc::from(bytes),
    }
}

fn paint(frame: &mut Frame, rect: StageRect, rgb: [u8; 3]) {
    let w = frame.width as usize;
    let buf = Arc::make_mut(&mut frame.bytes);
    for y in rect.y..(rect.y + rect.height).min(frame.height) {
        for x in rect.x..(rect.x + rect.width).min(frame.width) {
            let off = (y as usize * w + x as usize) * 4;
            buf[off..off + 3].copy_from_slice(&rgb);
        }
    }
}

fn reg(c: [f64; 4]) -> AnchoredRegion {
    AnchoredRegion { corners: c, zone: AnchorZone::Scale }
}

fn hsv_box(h0: f32, h1: f32) -> HsvRange {
    HsvRange { hue_deg: [h0, h1], saturation: [0.4, 1.0], value: [0.3, 1.0] }
}

fn sample_classifier() -> UafColorClassifier {
    UafColorClassifier {
        blue: Some(hsv_box(200.0, 260.0)),
        red: Some(hsv_box(340.0, 20.0)),
        yellow: Some(hsv_box(40.0, 80.0)),
        min_coverage: 0.12,
        min_margin: 0.05,
    }
}

fn ocr_in(mapper: &ViewportMapper, r: AnchoredRegion, text: &str, confidence: f32) -> OcrTextBox {
    OcrTextBox { text: text.into(), confidence, rect_px: r.pixels(mapper).unwrap() }
}

fn btn(r: AnchoredRegion, bg: HsvRange) -> ButtonSpec {
    ButtonSpec { region: r, background: bg, min_coverage: 0.5, min_contrast: 0.001, expected_label: None }
}

#[test]
fn public_templates_load_and_preserve_unverified_flag() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    let lex_raw = std::fs::read_to_string(root.join("uaf_cn_lexicon.json")).unwrap();
    let lay_raw = std::fs::read_to_string(root.join("uaf_roi_layout.json")).unwrap();
    let lex = UafLexicon::from_json_str(&lex_raw).unwrap();
    let lay = UafRoiLayout::from_json_str(&lay_raw).unwrap();
    assert!(!lex.verified_on_live_cn);
    assert!(!lay.verified_on_live_cn);
    assert_eq!(lex.schema_version, 1);
    assert_eq!(lay.schema_version, 1);

    // Uncalibrated template fails closed to None everywhere.
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let frame = solid(720, 1280, [120, 120, 120]);
    assert_eq!(observe_uaf_lobby(&frame, &mapper, &lay, &[], 0.9), UafLobbyObservation::default());
    assert_eq!(observe_uaf_training(&frame, &mapper, &lay, &[], 0.9, None), UafTrainingObservation::default());
    assert!(!observe_uaf_consultation(&frame, &mapper, &lay, Some(&lex), &[], 0.9).modal_visible);
    assert!(!observe_uaf_sport_overview(&frame, &mapper, &lay, Some(&lex), &[], 0.9).visible);
    assert!(!observe_uaf_tournament_result(&frame, &mapper, &lay, Some(&lex), &[], 0.9).visible);
    assert_eq!(probe_uaf_scene_tag(&frame, &mapper, &lay, &lex, &[], 0.9), None);

    // Invalid schema rejected.
    assert!(UafLexicon::from_json_str(r#"{"schema_version":2,"scenario":"uaf"}"#).is_err());
    assert!(UafRoiLayout::from_json_str(r#"{"schema_version":1,"scenario":"gm"}"#).is_err());
    assert!(UafRoiLayout::from_json_str(r#"{"schema_version":1,"scenario":"uaf","color_classifier":{"min_coverage":0.0,"min_margin":0.05}}"#).is_err());
}

#[test]
fn color_classifier_handles_distinct_colors_and_rejects_ambiguous_or_partial() {
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let r = reg([0.1, 0.1, 0.3, 0.3]);
    let cfg = sample_classifier();
    assert_eq!(classify_uaf_color(&solid(720, 1280, [20, 100, 240]), &mapper, r, &cfg), Some(UafSportColor::Blue));
    assert_eq!(classify_uaf_color(&solid(720, 1280, [240, 30, 30]), &mapper, r, &cfg), Some(UafSportColor::Red));
    assert_eq!(classify_uaf_color(&solid(720, 1280, [240, 220, 20]), &mapper, r, &cfg), Some(UafSportColor::Yellow));
    // Neutral grey -> None (below min_coverage).
    assert_eq!(classify_uaf_color(&solid(720, 1280, [120, 120, 120]), &mapper, r, &cfg), None);
    // 50/50 Blue/Red split -> None (below min_margin).
    let mut split = solid(720, 1280, [20, 100, 240]);
    let px = r.pixels(&mapper).unwrap();
    paint(&mut split, StageRect { x: px.x, y: px.y, width: px.width / 2, height: px.height }, [240, 30, 30]);
    assert_eq!(classify_uaf_color(&split, &mapper, r, &cfg), None);
    // Partial config (missing yellow) -> None (fail closed).
    let partial = UafColorClassifier { yellow: None, ..cfg };
    assert_eq!(classify_uaf_color(&solid(720, 1280, [20, 100, 240]), &mapper, r, &partial), None);
}

#[test]
fn overview_and_tournament_parse_15_sports_and_reject_ambiguous_ocr() {
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let frame = solid(720, 1280, [20, 20, 20]);
    let mut lay = UafRoiLayout { schema_version: 1, scenario: "uaf".into(), ..Default::default() };
    let mut lex = UafLexicon { schema_version: 1, scenario: "uaf".into(), ..Default::default() };
    lex.sport_overview.title.push("竞技一览".into());
    lex.tournament.win_badge_text.push("WIN".into());
    lex.tournament.lose_badge_text.push("LOSE".into());

    let hdr = reg([0.2, 0.05, 0.8, 0.1]);
    lay.sport_overview.header_region = Some(hdr);
    let mut boxes = vec![ocr_in(&mapper, hdr, "竞技一览", 0.99)];
    for (c, row) in lay.sport_overview.sport_level_cells.iter_mut().enumerate() {
        for (s, slot) in row.iter_mut().enumerate() {
            let x0 = 0.05 + s as f64 * 0.18;
            let y0 = 0.2 + c as f64 * 0.15;
            let cell = reg([x0, y0, x0 + 0.12, y0 + 0.08]);
            *slot = Some(cell);
            let txt = if c == 1 && s == 2 { "等级12 34".into() } else { format!("等级{}", c * 10 + s + 1) };
            boxes.push(ocr_in(&mapper, cell, &txt, 0.95));
        }
    }
    let obs = observe_uaf_sport_overview(&frame, &mapper, &lay, Some(&lex), &boxes, 0.9);
    assert!(obs.visible);
    assert_eq!(obs.sport_levels[0], Some(1));
    assert_eq!(obs.sport_levels[7], None); // "12 34" ambiguous -> None
    assert_eq!(obs.sport_levels[14], Some(25));
    assert_eq!(probe_uaf_scene_tag(&frame, &mapper, &lay, &lex, &boxes, 0.9), Some((SceneId::UafSportOverview, UAF_SUBPAGE_OVERVIEW_LEVELS)));
}

fn paint_button(frame: &mut Frame, mapper: &ViewportMapper, region: AnchoredRegion) -> ButtonSpec {
    let rect = region.pixels(mapper).unwrap();
    paint(frame, rect, [20, 100, 240]);
    paint(frame, StageRect { x: rect.x, y: rect.y, width: 10, height: 10 }, [255; 3]);
    btn(region, hsv_box(200.0, 260.0))
}

#[test]
fn direct_pair_preview_and_foreground_confirmation_read_their_own_board_and_count() {
    let m = ViewportMapper::from_size(720, 1280).unwrap();
    let mut frame = solid(720, 1280, [30; 3]);
    let mut lay = UafRoiLayout { color_classifier: sample_classifier(), ..Default::default() };
    let mut lex = UafLexicon::default();
    lex.consultation_modal.title.push("当前的竞技训练".into());
    lex.consultation_modal.confirm_title.push("商量竞技训练吗".into());
    lex.consultation_modal.no_selection.push("选择更换内容".into());
    let hdr = reg([0.2, 0.1, 0.65, 0.15]);
    let prompt = reg([0.1, 0.39, 0.6, 0.43]);
    let conf = reg([0.2, 0.2, 0.76, 0.25]);
    let left = reg([0.1, 0.7, 0.2, 0.75]);
    let middle = reg([0.25, 0.7, 0.35, 0.75]);
    let right = reg([0.4, 0.7, 0.5, 0.75]);
    let count = reg([0.2, 0.6, 0.3, 0.65]);
    let current = reg([0.12, 0.3, 0.2, 0.36]);
    let after = reg([0.12, 0.5, 0.2, 0.56]);
    let cm = &mut lay.consultation_modal;
    cm.selection.header_region = Some(hdr);
    cm.selection.remaining_region = Some(left);
    cm.selection.projected_remaining_region = Some(right);
    cm.remaining_before_selection = Some(middle);
    cm.no_selection_region = Some(prompt);
    cm.confirmation.header_region = Some(conf);
    cm.confirmation.remaining_region = Some(count);
    cm.selection.current_board[0] = Some(current);
    cm.selection.after_board[0] = Some(after);
    cm.confirmation.current_board[3] = Some(current);
    cm.confirmation.after_board[3] = Some(after);
    cm.pair_buttons.red_to_blue = Some(paint_button(&mut frame, &m, reg([0.25, 0.8, 0.40, 0.9])));
    cm.confirmation.action_button = Some(paint_button(&mut frame, &m, reg([0.64, 0.63, 0.85, 0.72])));
    paint(&mut frame, current.pixels(&m).unwrap(), [245, 26, 17]);
    paint(&mut frame, after.pixels(&m).unwrap(), [20, 100, 240]);
    let read = |boxes: &[OcrTextBox]| observe_uaf_consultation(&frame, &m, &lay, Some(&lex), boxes, 0.9);
    let title = ocr_in(&m, hdr, "当前的竞技训练", 0.99);
    let idle = read(&[title.clone(), ocr_in(&m, prompt, "请选择更换内容", 0.99), ocr_in(&m, middle, "2次", 0.99)]);
    assert_eq!((idle.no_selection, idle.remaining, idle.after_board), (true, Some(2), [None; 5]));
    let mut boxes = vec![title, ocr_in(&m, left, "2", 0.99), ocr_in(&m, right, "1", 0.99)];
    let selected = read(&boxes);
    assert_eq!((selected.remaining, selected.projected_remaining), (Some(2), Some(1)));
    assert_eq!(selected.current_board[0], Some(UafSportColor::Red));
    assert_eq!(selected.after_board[0], Some(UafSportColor::Blue));
    assert_eq!(selected.pair_buttons.len(), 1);
    assert!(selected.confirm_button.is_none());
    assert_eq!(probe_uaf_scene_tag(&frame, &m, &lay, &lex, &boxes, 0.9), Some((SceneId::UafConsultation, UAF_SUBPAGE_CONSULT_IDLE)));
    boxes.remove(1);
    assert_eq!(read(&boxes).remaining, None);
    boxes.push(ocr_in(&m, conf, "要与她商量竞技训练吗？", 0.99));
    boxes.push(ocr_in(&m, count, "2", 0.99));
    let checked = read(&boxes);
    assert!(checked.is_confirm_submodal && checked.confirm_button.is_some());
    assert!(checked.pair_buttons.is_empty());
    assert_eq!(checked.current_board[3], Some(UafSportColor::Red));
    assert_eq!(checked.after_board[3], Some(UafSportColor::Blue));
    assert_eq!(checked.remaining, Some(2));
    assert_eq!(probe_uaf_scene_tag(&frame, &m, &lay, &lex, &boxes, 0.9), Some((SceneId::UafConsultation, UAF_SUBPAGE_CONSULT_CONFIRM)));
}

#[test]
fn page_headers_use_their_own_anchors_and_never_activate_a_footer_skip() {
    let m = ViewportMapper::from_size(720, 1280).unwrap();
    let mut f = solid(720, 1280, [40; 3]);
    let mut lay = UafRoiLayout::default();
    let mut lex = UafLexicon::default();
    let open = reg([0.35, 0.55, 0.65, 0.59]);
    let concert = reg([0.17, 0.61, 0.83, 0.66]);
    let footer = reg([0.7, 0.87, 0.9, 0.91]);
    let go = reg([0.3, 0.8, 0.66, 0.86]);
    lex.tournament.opening_title.push("大赛期待值".into());
    lex.concert_prompt.title.push("确定要前往演出吗".into());
    lay.tournament_open.header_region = Some(open);
    lay.concert_prompt.header_region = Some(concert);
    lay.tournament_open.start_button = Some(paint_button(&mut f, &m, go));
    let mut b = vec![ocr_in(&m, footer, "跳过", 0.99)];
    let tag = |boxes: &[OcrTextBox]| probe_uaf_scene_tag(&f, &m, &lay, &lex, boxes, 0.9);
    assert_eq!(tag(&b), None);
    b.push(ocr_in(&m, concert, "大赛期待值", 0.99));
    assert_eq!(tag(&b), None);
    b.pop();
    b.push(ocr_in(&m, open, "大赛期待值", 0.99));
    assert_eq!(tag(&b), Some((SceneId::SystemModal, UAF_SUBPAGE_TOURNAMENT_OPEN)));
    assert!(matches!(observe_uaf_prompt(&f, &m, &lay, &lex, &b, 0.9), Some(UafPrompt::Opening(Some(_)))));
    b.push(ocr_in(&m, concert, "确定要前往演出吗？", 0.99));
    assert_eq!(tag(&b), Some((SceneId::SystemModal, UAF_SUBPAGE_CONCERT_PROMPT)));
    assert_eq!(observe_uaf_prompt(&f, &m, &lay, &lex, &b, 0.9), Some(UafPrompt::Concert(None)));
}

#[test]
fn result_dialog_and_summary_use_distinct_buttons_and_position_independent_rows() {
    let m = ViewportMapper::from_size(720, 1280).unwrap();
    let mut f = solid(720, 1280, [40; 3]);
    let mut lay = UafRoiLayout::default();
    let mut lex = UafLexicon::default();
    let header = reg([0.2, 0.12, 0.74, 0.17]);
    let detail = reg([0.5, 0.80, 0.7, 0.85]);
    let name = reg([0.1, 0.32, 0.55, 0.36]);
    let badge = reg([0.61, 0.32, 0.8, 0.36]);
    let summary = reg([0.28, 0.8, 0.49, 0.85]);
    lay.tournament_result.header_region = Some(header);
    lay.tournament_result.result_list = Some(reg([0.05, 0.2, 0.95, 0.78]));
    lay.tournament_summary.header_region = Some(detail);
    lay.tournament_summary.total_wins_region = Some(summary);
    lay.tournament_result.advance_button = Some(paint_button(&mut f, &m, reg([0.3, 0.69, 0.72, 0.75])));
    lay.tournament_summary.advance_button = Some(paint_button(&mut f, &m, reg([0.3, 0.88, 0.72, 0.95])));
    lex.tournament.result_title.push("大赛成绩".into());
    lex.tournament.summary_title.push("结果详情".into());
    lex.tournament.win_badge_text.push("WIN".into());
    lex.tournament.lose_badge_text.push("LOSE".into());
    lex.sports_names.red[3] = "巨力投掷".into();
    let read = |boxes: &[OcrTextBox]| observe_uaf_tournament_result(&f, &m, &lay, Some(&lex), boxes, 0.9);
    let mut b = vec![ocr_in(&m, detail, "结果详情", 0.99), ocr_in(&m, summary, "优胜数14", 0.99)];
    let second = read(&b);
    assert_eq!(second.total_wins, Some(14));
    assert_eq!(second.results, [None; 15]);
    assert!(second.advance_button.is_some());
    b.extend([ocr_in(&m, header, "大赛成绩", 0.99), ocr_in(&m, name, "巨力投掷", 0.99), ocr_in(&m, badge, "WIN", 0.99)]);
    let first = read(&b);
    assert_ne!(first.advance_button, second.advance_button);
    assert!(first.advance_button.is_some());
    assert_eq!(first.results[8], Some(true));
    assert_eq!(first.results.iter().flatten().count(), 1);
    assert_eq!(first.total_wins, None);
    b.push(ocr_in(&m, badge, "LOSE", 0.99));
    assert_eq!(read(&b).results, [None; 15]);
}

#[test]
fn camp_lobby_reads_the_shifted_consultation_and_no_friend_badge() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    let lay = UafRoiLayout::from_json_str(&std::fs::read_to_string(root.join("uaf_roi_layout.json")).unwrap()).unwrap();
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let l = &lay.lobby;
    let look = |camp: bool| {
        let (button, count) = if camp {
            (l.camp_consultation_button.as_ref().unwrap().region, l.camp_consultation_remaining.unwrap())
        } else {
            (l.consultation_button.as_ref().unwrap().region, l.consultation_remaining.unwrap())
        };
        let mut frame = solid(720, 1280, [240, 240, 240]);
        let r = button.pixels(&mapper).unwrap();
        paint(&mut frame, r, [255, 140, 40]);
        paint(&mut frame, StageRect { x: r.x + r.width / 2, width: 8, ..r }, [255, 255, 255]);
        // Pink art where the ordinary outing button would carry the badge.
        let badge = l.friend_outing_badge.unwrap().region.pixels(&mapper).unwrap();
        paint(&mut frame, badge, [250, 60, 130]);
        let outing_y = if camp { 1010 } else { 1140 };
        let boxes = [
            ocr_in(&mapper, button, "商量", 0.99), ocr_in(&mapper, count, "2", 0.99),
            OcrTextBox { text: "外出".into(), confidence: 0.99, rect_px: StageRect { x: 250, y: outing_y, width: 60, height: 36 } },
        ];
        (observe_uaf_lobby(&frame, &mapper, &lay, &boxes, 0.9), r)
    };
    for (camp, friend) in [(false, Some(true)), (true, None)] {
        let (seen, r) = look(camp);
        assert_eq!(seen.consultation_button, Some(((r.x + r.width / 2) as i32, (r.y + r.height / 2) as i32)));
        assert_eq!((seen.consultations_remaining, seen.friend_badge), (Some(2), friend), "camp {camp}");
    }
}

#[test]
fn last_tournament_opens_and_the_concert_question_is_declined() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    let read = |name| std::fs::read_to_string(root.join(name)).unwrap();
    let lay = UafRoiLayout::from_json_str(&read("uaf_roi_layout.json")).unwrap();
    let lex = UafLexicon::from_json_str(&read("uaf_cn_lexicon.json")).unwrap();
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let mut frame = solid(720, 1280, [90, 90, 90]);
    let title = |region: Option<AnchoredRegion>, text| [ocr_in(&mapper, region.unwrap(), text, 0.99)];
    let opening = title(lay.tournament_open.header_region, "大赛期待值");
    // The button of the last tournament is not one we know, its place is.
    let Some(UafPrompt::Opening(Some((x, y)))) = observe_uaf_prompt(&frame, &mapper, &lay, &lex, &opening, 0.9) else { panic!() };
    assert!((327..=393).contains(&x) && (1017..=1083).contains(&y));

    let question = title(lay.concert_prompt.header_region, "确定要前往演出吗？");
    paint(&mut frame, StageRect { x: 60, y: 880, width: 284, height: 80 }, [250, 250, 250]);
    paint(&mut frame, StageRect { x: 190, y: 905, width: 20, height: 30 }, [120, 60, 20]);
    let Some(UafPrompt::Concert(Some((x, _)))) = observe_uaf_prompt(&frame, &mapper, &lay, &lex, &question, 0.9) else { panic!() };
    assert!(x < 344);
}

/// Recorded on 24 December, turn 65: the first level 100 of any career.
#[test]
fn a_level_of_100_that_touches_its_neighbour_is_read_with_it() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    let read = |name: &str| std::fs::read_to_string(root.join(name)).unwrap();
    let lex = UafLexicon::from_json_str(&read("uaf_cn_lexicon.json")).unwrap();
    let lay = UafRoiLayout::from_json_str(&read("uaf_roi_layout.json")).unwrap();
    let (frame, mapper) = (solid(720, 1280, [250; 3]), ViewportMapper::from_size(720, 1280).unwrap());
    let title = ocr_in(&mapper, lay.sport_overview.header_region.unwrap(), &lex.sport_overview.title[0], 0.99);
    let at = |(text, corners): &(&str, [f64; 4])| ocr_in(&mapper, reg(*corners), text, 0.99);
    let rest = [
        ("等级82", [0.3875, 0.1586, 0.4847, 0.1758]), ("等级73", [0.4931, 0.1586, 0.5917, 0.1758]),
        ("等级84", [0.6, 0.157, 0.7014, 0.1766]), ("等级52等级66", [0.7056, 0.1562, 0.9139, 0.1773]),
        ("等级55", [0.6014, 0.3898, 0.6986, 0.407]), ("等级52", [0.7083, 0.3898, 0.8069, 0.407]),
        ("等级60", [0.8181, 0.3898, 0.9111, 0.407]), ("最大", [0.4069, 0.4055, 0.4653, 0.4234]),
        ("等级88", [0.3875, 0.6195, 0.4847, 0.6391]), ("等级61", [0.4903, 0.6195, 0.5889, 0.6391]),
        ("等级65", [0.6, 0.6195, 0.6972, 0.6391]), ("等级50", [0.7111, 0.6195, 0.8056, 0.6391]),
        ("等级59", [0.8181, 0.6211, 0.9111, 0.6383]),
    ];
    let levels = |more: &[(&str, [f64; 4])]| {
        let boxes: Vec<_> = rest.iter().chain(more).map(at).chain([title.clone()]).collect();
        observe_uaf_sport_overview(&frame, &mapper, &lay, Some(&lex), &boxes, 0.9).sport_levels
    };
    let page = [82, 73, 84, 52, 66, 100, 63, 55, 52, 60, 88, 61, 65, 50, 59].map(Some);
    assert_eq!(levels(&[("等级100等级63", [0.375, 0.3875, 0.5972, 0.4086])]), page);
    assert_eq!(levels(&[("等级100", [0.3789, 0.3898, 0.4847, 0.407]), ("等级63", [0.4931, 0.3898, 0.5889, 0.407])]), page);
    // An unread neighbour is not made up.
    let mut one = page;
    one[6] = None;
    assert_eq!(levels(&[("等级100", [0.3789, 0.3898, 0.4847, 0.407])]), one);
}

/// Recorded in two careers: the box begins inside the last 0 of the level on its left.
#[test]
fn a_level_with_a_piece_of_its_neighbour_in_front_is_read() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    let read = |name: &str| std::fs::read_to_string(root.join(name)).unwrap();
    let lex = UafLexicon::from_json_str(&read("uaf_cn_lexicon.json")).unwrap();
    let lay = UafRoiLayout::from_json_str(&read("uaf_roi_layout.json")).unwrap();
    let (frame, mapper) = (solid(720, 1280, [250; 3]), ViewportMapper::from_size(720, 1280).unwrap());
    let title = ocr_in(&mapper, lay.sport_overview.header_region.unwrap(), &lex.sport_overview.title[0], 0.99);
    let row = |texts: &[(&str, f32, [u32; 4])]| {
        let boxes: Vec<_> = texts.iter().map(|&(text, confidence, [x, y, width, height])| OcrTextBox {
            text: text.into(), confidence, rect_px: StageRect { x, y, width, height },
        }).chain([title.clone()]).collect();
        observe_uaf_sport_overview(&frame, &mapper, &lay, Some(&lex), &boxes, 0.9).sport_levels[..5].to_vec()
    };
    let after_80 = [("等级88", 0.999, [279, 209, 70, 23]), ("等级80", 0.999, [340, 209, 89, 23]),
        ("）等级84", 0.981, [417, 209, 101, 23]), ("等级61", 0.999, [508, 209, 72, 23]),
        ("等级66", 0.998, [585, 209, 70, 23]), ("球类项目合计等级", 0.997, [42, 255, 175, 26])];
    assert_eq!(row(&after_80), [88, 80, 84, 61, 66].map(Some));
    let after_10 = [("等级10", 0.999, [279, 209, 70, 23]), ("）等级20", 0.991, [340, 209, 86, 23]),
        ("等级18", 0.999, [430, 209, 76, 23]), ("等级11", 0.999, [508, 209, 70, 23]),
        ("等级27", 0.999, [588, 210, 64, 22])];
    assert_eq!(row(&after_10), [10, 20, 18, 11, 27].map(Some));
}

#[test]
fn overview_digits_must_be_clear_and_agree_with_the_printed_number() {
    let rect_px = StageRect { x: 257, y: 121, width: 47, height: 22 };
    let label = |text: &str, confidence| OcrTextBox { text: text.into(), rect_px, confidence };
    let read = |boxes: &[OcrTextBox], digits, score| level_digits(rect_px, boxes, 0.9, |r| {
        assert_eq!(r, StageRect { x: 281, y: 125, width: 23, height: 14 });
        Some(label(digits, score))
    });
    let weak = [label("等级36", 0.84)];
    assert_eq!(read(&weak, "36", 0.99), Some(36));
    assert_eq!(read(&[label("婷级29", 0.78)], "29", 0.99), Some(29));
    assert_eq!(read(&weak, "36", 0.89), None);
    assert_eq!(read(&weak, "6", 0.99), None);
    assert_eq!(read(&[label("等级12 34", 0.95)], "34", 0.99), None);
    assert_eq!(read(&[label("等级36", 0.94), label("36", 0.93)], "36", 0.99), None);
    assert_eq!(read(&[], "100", 0.99), Some(100));
    for text in ["00", "0", "101", "+4", "3O", "7 1"] {
        assert_eq!(read(&[], text, 0.99), None, "{text}");
    }
}
