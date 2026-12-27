use std::sync::Arc;

use uma_brain::{Aptitude, ObservedAptitudes};
use uma_core::AptitudeProvenance::{self, VisualPrepConfirm, VisualStatusPanel};
use uma_core::{
    CommitSeq, Frame, ObservedFullAptitudes, PixelFormat, SceneId, SnapshotIdentity, SourceEpoch,
    StageRect, RaceSurface,
};
use uma_engine::vision_aptitudes::{AptitudePeekGate, AptitudeTracker};
use uma_vision::OcrTextBox;
use uma_vision::aptitude_status::{
    read_aptitude_grid, read_prep_confirm_aptitudes, read_trainee_status,
};

const FULL: ObservedFullAptitudes = ObservedFullAptitudes {
    surface: [Some(7), Some(6)],
    distance: [Some(5), Some(4), Some(3), Some(2)],
    strategy: [Some(1), Some(0), Some(6), Some(7)],
};

fn word(text: &str, x: u32, y: u32, width: u32) -> OcrTextBox {
    OcrTextBox {
        text: text.into(),
        confidence: 0.98,
        rect_px: StageRect {
            x,
            y,
            width,
            height: 20,
        },
    }
}

fn paint(frame: &mut Frame, r: StageRect, mut rgb: [u8; 3]) {
    if frame.format == PixelFormat::Bgr8 {
        rgb.reverse();
    }
    let stride = frame.channels();
    let bytes = Arc::make_mut(&mut frame.bytes);
    for y in r.y..r.y + r.height {
        for x in r.x..r.x + r.width {
            let i = (y * frame.width + x) as usize * stride;
            bytes[i..i + 3].copy_from_slice(&rgb);
        }
    }
}

fn fixture(strategy: &str, format: PixelFormat, scale: u32) -> (Frame, Vec<OcrTextBox>) {
    let mut frame = Frame {
        frame_id: 13,
        captured_at_ms: 42,
        width: 640 * scale,
        height: 1024 * scale,
        format,
        bytes: Arc::from([]),
    };
    frame.bytes = vec![255; frame.expected_byte_len().unwrap()].into();
    let mut boxes = vec![
        word("场地适应性", 20, 300, 100),
        word("距离适应性", 20, 340, 100),
        word(strategy, 20, 380, 100),
    ];
    for (i, (name, letter, rgb)) in [
        ("草地", "S", [222, 174, 64]),
        ("泥地", "A", [242, 145, 87]),
        ("短距离", "B", [240, 129, 163]),
        ("英里", "C", [77, 193, 68]),
        ("中距离", "D", [36, 185, 233]),
        ("长距离", "E", [198, 116, 227]),
        ("领跑", "F", [131, 138, 206]),
        ("跟前", "G", [150, 150, 150]),
        ("居中", "A", [244, 152, 92]),
        ("后追", "S", [235, 188, 68]),
    ]
    .into_iter()
    .enumerate()
    {
        let (row, col) = match i {
            0..=1 => (0, i),
            2..=5 => (1, i - 2),
            _ => (2, i - 6),
        };
        let x = 144 + col as u32 * 116;
        let y = 300 + row * 40;
        boxes.push(word(name, x, y, 56));
        let badge = word(letter, x + 68, y, 20);
        let r = badge.rect_px;
        paint(
            &mut frame,
            StageRect {
                x: scale * r.x,
                y: scale * r.y,
                width: scale * r.width,
                height: scale * r.height,
            },
            rgb,
        );
        boxes.push(badge);
    }
    for b in &mut boxes {
        let r = &mut b.rect_px;
        r.x *= scale;
        r.y *= scale;
        r.width *= scale;
        r.height *= scale;
    }
    boxes.reverse();
    (frame, boxes)
}

fn panel() -> (Frame, Vec<OcrTextBox>) {
    fixture("跑法适应性", PixelFormat::Rgba8, 1)
}

fn find<'a>(boxes: &'a mut [OcrTextBox], label: &str) -> &'a mut OcrTextBox {
    boxes.iter_mut().find(|b| b.text == label).unwrap()
}

#[test]
fn both_strategy_headers_and_all_eight_grades_survive_scale_and_ocr_order() {
    for (name, format, scale) in [
        ("跑法适应性", PixelFormat::Rgba8, 1),
        ("脚质适应性", PixelFormat::Bgr8, 2),
    ] {
        let (frame, boxes) = fixture(name, format, scale);
        let status = read_trainee_status(&frame, &boxes).unwrap();
        assert_eq!(status.grades, FULL);
        assert_eq!(status.five_status, [None; 5]);
        assert_eq!((status.mood, status.close_button), (None, None));
    }
}

#[test]
fn merged_label_and_grade_need_color_at_the_trailing_glyph() {
    let (mut frame, mut boxes) = panel();
    let glyph = find(&mut boxes, "C").rect_px;
    boxes.retain(|b| b.text != "C");
    let label = find(&mut boxes, "英里");
    label.text = "英里 C".into();
    label.rect_px.width = 88;
    assert_eq!(read_aptitude_grid(&frame, &boxes), FULL);
    paint(&mut frame, glyph, [255; 3]);
    assert_eq!(read_aptitude_grid(&frame, &boxes).distance[1], None);
}

#[test]
fn conflicting_weak_ambiguous_or_duplicate_letters_are_unknown() {
    let (frame, mut boxes) = panel();
    find(&mut boxes, "B").text = "A".into();
    find(&mut boxes, "C").confidence = 0.45;
    find(&mut boxes, "D").text = "D0".into();
    let duplicate = find(&mut boxes, "E").clone();
    boxes.push(duplicate);
    let grid = read_aptitude_grid(&frame, &boxes);
    assert_eq!(grid.distance, [None; 4]);
    assert_eq!(grid.strategy, FULL.strategy);
}

#[test]
fn mixed_badges_and_grey_or_white_backgrounds_do_not_supply_missing_grades() {
    let (mut frame, mut boxes) = panel();
    let r = find(&mut boxes, "B").rect_px;
    paint(&mut frame, StageRect { width: 10, ..r }, [242, 145, 87]);
    paint(&mut frame, find(&mut boxes, "G").rect_px, [255; 3]);
    boxes.retain(|b| b.text != "F");
    let g = read_aptitude_grid(&frame, &boxes);
    assert_eq!(g.distance[0], None);
    assert_eq!(g.strategy, [None, None, Some(6), Some(7)]);
}

#[test]
fn missing_labels_headers_and_clipped_rows_never_shift_grades() {
    let (mut frame, mut boxes) = panel();
    boxes.retain(|b| !matches!(b.text.as_str(), "距离适应性" | "草地"));
    let g = read_aptitude_grid(&frame, &boxes);
    assert_eq!(g.surface, [None, Some(6)]);
    assert_eq!(g.distance, [None; 4]);
    assert_eq!(g.strategy, FULL.strategy);
    assert!(read_trainee_status(&frame, &boxes).is_none());
    frame.height = 396;
    assert_eq!(read_aptitude_grid(&frame, &boxes).strategy, [None; 4]);
    frame.bytes = Arc::from([0; 10]);
    assert_eq!(read_aptitude_grid(&frame, &boxes), Default::default());
}

#[test]
fn veteran_tabs_independently_exclude_status_and_passive_seed() {
    let (frame, boxes) = panel();
    for tab in [
        "养成信息",
        "因子",
        "养成信息 技能 因子",
        "养 成 信 息",
        "因 子",
    ] {
        let mut veteran = boxes.clone();
        veteran.push(word(tab, 220, 510, 150));
        veteran.push(word("关闭", 300, 930, 40));
        assert!(read_trainee_status(&frame, &veteran).is_none());
        assert_eq!(read_aptitude_grid(&frame, &veteran), Default::default());
        assert!(read_prep_confirm_aptitudes(SceneId::PrepConfirm, &frame, &veteran).is_none());
    }
}

#[test]
fn row_association_rejects_unrelated_letters_slivers_and_disordered_columns() {
    let (frame, mut boxes) = panel();
    find(&mut boxes, "跑法适应性").text = "跑法 适应性".into();
    find(&mut boxes, "B").rect_px.width = 1;
    find(&mut boxes, "C").rect_px.y += 24;
    find(&mut boxes, "草地").text = "泥地".into();
    let grid = read_trainee_status(&frame, &boxes).unwrap().grades;
    assert_eq!(grid.surface, [None; 2]);
    assert_eq!(grid.distance, [None, None, Some(3), Some(2)]);
    assert_eq!(grid.strategy, FULL.strategy);
    find(&mut boxes, "领跑").rect_px.x = 430;
    assert_eq!(read_aptitude_grid(&frame, &boxes).strategy, [None; 4]);
    boxes.push(word("脚质适应性", 20, 380, 100));
    assert!(read_trainee_status(&frame, &boxes).is_none());
}

#[test]
fn cold_attach_observes_only_uniquely_labeled_stats_mood_and_close() {
    let (frame, mut boxes) = panel();
    boxes.extend([
        word("能力详情", 260, 55, 100),
        word("干劲", 350, 100, 48),
        word("极佳", 410, 100, 40),
        word("关闭", 300, 930, 40),
        word("速度", 60, 200, 40),
        word("1202/1500", 40, 232, 80),
        word("耐力", 180, 200, 40),
        word("922", 180, 232, 40),
        word("力量：987", 300, 200, 84),
        word("毅力", 420, 200, 40),
        word("746", 420, 232, 40),
        word("智力", 540, 200, 40),
        word("888", 540, 232, 40),
    ]);
    let s = read_trainee_status(&frame, &boxes).unwrap();
    assert_eq!(s.five_status, [1202, 922, 987, 746, 888].map(Some));
    assert_eq!((s.mood, s.close_button), (Some(5), Some((320, 940))));
    find(&mut boxes, "922").text = "0".into();
    find(&mut boxes, "888").text = "8B8".into();
    boxes.extend([
        word("关闭", 200, 900, 40),
        word("4", 402, 100, 20),
        word("717", 420, 234, 40),
    ]);
    let s = read_trainee_status(&frame, &boxes).unwrap();
    assert_eq!(s.five_status, [Some(1202), None, Some(987), None, None]);
    assert_eq!((s.mood, s.close_button), (None, None));
}

fn identity() -> SnapshotIdentity {
    SnapshotIdentity {
        instance_id: "device-1".into(),
        run_id: "run-1".into(),
        source_epoch: SourceEpoch(2),
        commit_seq: CommitSeq(3),
    }
}

fn assert_unknown(tracker: &AptitudeTracker) {
    assert_eq!(
        tracker.project(Some(RaceSurface::Turf), None),
        (
            ObservedAptitudes::default(),
            AptitudeProvenance::Unobserved,
            None
        )
    );
    assert_eq!(tracker.project_style_aptitudes(), None);
}

#[test]
fn prep_confirmation_passively_seeds_until_an_inheritance_even_without_a_turn() {
    let (frame, mut boxes) = panel();
    boxes.push(word("开始养成", 320, 920, 100));
    assert!(read_trainee_status(&frame, &boxes).is_none());
    assert!(read_prep_confirm_aptitudes(SceneId::PrepDeck, &frame, &boxes).is_none());
    assert!(read_prep_confirm_aptitudes(SceneId::PrepConfirm, &frame, &[]).is_none());
    let seed = read_prep_confirm_aptitudes(SceneId::PrepConfirm, &frame, &boxes).unwrap();
    assert_eq!(seed, FULL);
    let mut tracker = AptitudeTracker::default();
    assert_unknown(&tracker);
    tracker.record_visual(&identity(), 0, Some(42), VisualPrepConfirm, seed);
    tracker.note_scene(SceneId::Training, Some(20));
    let (_, source, revision) = tracker.project(Some(RaceSurface::Turf), None);
    assert_eq!((source, revision), (VisualPrepConfirm, Some(1)));
    assert_eq!(tracker.project_style_aptitudes(), Some([1, 0, 6, 7]));
    tracker.note_scene(SceneId::Inheritance, None);
    tracker.note_scene(SceneId::Training, Some(20));
    assert!(tracker.current().unwrap().stale);
    assert_unknown(&tracker);
}

#[test]
fn april_crossings_include_skips_but_do_not_expire_a_same_turn_refresh() {
    use uma_vision::turn_reader::parse_cn_calendar;
    let mut tracker = AptitudeTracker::default();
    tracker.record_visual(&identity(), 2, None, VisualStatusPanel, FULL);
    for date in ["经典级4月前", "资深级4月前"] {
        let boundary = parse_cn_calendar(date, None).unwrap();
        tracker.note_scene(SceneId::Training, Some(boundary - 1));
        assert!(!tracker.current().unwrap().stale);
        tracker.note_scene(SceneId::SkillPurchase, Some(boundary));
        assert_unknown(&tracker);
        tracker.record_visual(&identity(), boundary - 1, None, VisualStatusPanel, FULL);
        tracker.note_scene(SceneId::RaceEntry, Some(boundary + 2));
        assert_unknown(&tracker);
        tracker.record_visual(&identity(), boundary, None, VisualStatusPanel, FULL);
        tracker.note_scene(SceneId::Training, Some(boundary));
        assert!(!tracker.current().unwrap().stale);
    }
}

#[test]
fn identity_invalidation_respects_the_full_binding_and_monotonic_revision() {
    let mut tracker = AptitudeTracker::default();
    let later = SnapshotIdentity {
        commit_seq: CommitSeq(7),
        ..identity()
    };
    for (i, (new, trainee, handoff)) in [
        (
            SnapshotIdentity {
                instance_id: "other".into(),
                ..identity()
            },
            Some(42),
            false,
        ),
        (
            SnapshotIdentity {
                run_id: "other".into(),
                ..identity()
            },
            Some(42),
            false,
        ),
        (
            SnapshotIdentity {
                source_epoch: SourceEpoch(3),
                ..identity()
            },
            Some(42),
            false,
        ),
        (identity(), Some(43), false),
        (identity(), None, false),
        (identity(), Some(42), true),
    ]
    .into_iter()
    .enumerate()
    {
        tracker.record_visual(&identity(), 4, Some(42), VisualStatusPanel, FULL);
        tracker.invalidate_on_run_or_handoff(&later, Some(42), false);
        assert_eq!(tracker.current().unwrap().revision, i as u64 + 1);
        assert_eq!(tracker.observed_commit_seq(), Some(CommitSeq(3)));
        tracker.invalidate_on_run_or_handoff(&new, trainee, handoff);
        assert!(tracker.current().is_none());
        assert_eq!(tracker.observed_commit_seq(), None);
        assert_unknown(&tracker);
    }
}


#[test]
fn a_page_that_fades_takes_nothing_away_and_after_an_inheritance_only_new_grades_count() {
    let mut tracker = AptitudeTracker::default();
    tracker.record_visual(&identity(), 4, None, VisualStatusPanel, FULL);
    let mut partial = FULL;
    partial.surface[0] = None;
    partial.strategy[1] = Some(8);
    // 26 December, turn 25: all ten grades, then the page closing over them.
    for fading in [partial, ObservedFullAptitudes::default()] {
        tracker.record_visual(&identity(), 5, None, VisualStatusPanel, fading);
        assert_eq!((tracker.current().unwrap().grades, tracker.current().unwrap().turn), (FULL, 4));
    }
    tracker.record_visual(&identity(), 5, Some(42), VisualStatusPanel, partial);
    assert_eq!(tracker.project_style_aptitudes(), None, "another trainee");
    tracker.record_visual(&identity(), 5, None, VisualStatusPanel, FULL);
    tracker.note_scene(SceneId::Training, Some(31));
    tracker.record_visual(&identity(), 31, None, VisualStatusPanel, partial);
    assert_eq!(tracker.project_style_aptitudes(), None);
    assert_eq!(tracker.project(Some(RaceSurface::Turf), None), (Default::default(), AptitudeProvenance::Unobserved, None));
    assert_eq!(tracker.project(Some(RaceSurface::Dirt), None).0.surface, FULL.surface[1].and_then(Aptitude::from_u8));
    tracker.record_visual(
        &identity(),
        31,
        None,
        AptitudeProvenance::ExplicitOverride,
        FULL,
    );
    assert_unknown(&tracker);
}

#[test]
fn peek_claim_is_spent_even_when_the_panel_never_opens_or_reads() {
    let mut gate = AptitudePeekGate::default();
    assert!(gate.try_begin("first", 9, 1));
    for _ in 0..10 {
        assert!(!gate.try_begin("first", 9, 1));
    }
    assert!(gate.try_begin("first", 9, 2));
    assert!(!gate.try_begin("first", 9, 1));
    assert!(gate.try_begin("first", 10, 1));
    assert!(!gate.try_begin("first", 9, 2));
    assert!(gate.try_begin("second", 9, 1));
    assert!(!gate.try_begin("second", 9, 1));
}
