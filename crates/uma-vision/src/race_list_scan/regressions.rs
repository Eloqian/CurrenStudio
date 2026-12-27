use super::tests::{mk_frame, ocr};
use super::*;
use crate::ButtonSpec;

#[test]
fn banner_case_does_not_affect_title_or_abbreviation_retention() {
    let rect = StageRect { x: 0, y: 0, width: 360, height: 640 };
    let joined = |label| {
        let title = ocr("杯", [0.2, 0.5, 0.6, 0.6], 360, 640);
        let logo = ocr(label, [0.2, 0.3, 0.6, 0.4], 360, 640);
        join_ocr(&[title, logo], rect, 0.85, &[])
    };
    for logo in ["JAPAN CUP", "Arima Kinen", "TENNO SHO", "TAKAMATSUNOMIYA",
        "TAKARAZUKA", "DERBY", "OAKS", "oaks", "GI", "GII", "GIII"] {
        assert_eq!(joined(logo), "杯");
    }
    for name in ["NHK", "JBC", "URA", "OP", "Pre-OP", "G1", "G2", "G3",
        "GⅠ", "GⅡ", "GⅢ", "L'Arc"] {
        assert_eq!(joined(name), format!("{name}杯"));
    }
}

#[test]
fn countdown_requires_agreement_and_a_consistent_deficit() {
    let (w, h) = (360, 640);
    let (f, m) = mk_frame(w, h, &[]);
    let countdown = |s| ocr(s, [0.05, 0.055, 0.11, 0.09], w, h);
    let goal = |s| ocr(s, [0.52, 0.085, 0.69, 0.103], w, h);
    let read = |boxes: &[OcrTextBox]| observe_goal_fan_urgency(&f, &m, boxes);
    for s in ["3", "3回合", "剩余 3回合"] {
        assert_eq!(read(&[countdown(s), goal("剩余 1,000人")]), Some((3, 1000)));
    }
    for s in ["0", "4回合", "31"] {
        assert_eq!(
            read(&[countdown(s), countdown("3"), goal("剩余 1人")]),
            None
        );
    }
    assert_eq!(read(&[countdown("0"), goal("剩余 1人")]), None);
    assert_eq!(read(&[countdown("31"), goal("剩余 1人")]), None);
    assert_eq!(
        read(&[countdown("3"), goal("参赛条件已达成")]),
        Some((3, 0))
    );
    assert_eq!(read(&[countdown("3"), goal("剩余 0人")]), Some((3, 0)));
    assert_eq!(
        read(&[countdown("3"), goal("剩余 1人"), goal("参赛条件已达成")]),
        None
    );
}

#[test]
fn the_notice_names_the_finishes_a_goal_still_lacks() {
    let line = |text: &str| ocr(text, [0.2, 0.4, 0.8, 0.42], 360, 640);
    let read = |lines: &[&str]| observe_goal_places_missing(&lines.iter().map(|text| line(text)).collect::<Vec<_>>());
    let title = "目标达成次数不足";
    assert_eq!(read(&[title, "还需在重赏赛事2次进入第3，努力达成吧。"]), Some((2, 3)));
    // The digit of a grade is no count.
    assert_eq!(read(&[title, "还需在G1赛事1次进入第5，努力达成吧。"]), Some((1, 5)));
    assert_eq!(read(&[title, "还需在重赏赛事次进入第3，努力达成吧。"]), None);
    assert_eq!(read(&["还需在重赏赛事2次进入第3，努力达成吧。"]), None);
}

#[test]
fn incomplete_or_obscured_pair_is_not_a_mark_count() {
    let (f, m) = mk_frame(
        720,
        1280,
        &[
            ([0.793, 0.600, 0.832, 0.621], [240, 190, 30, 255]),
            ([0.793, 0.700, 0.832, 0.748], [0, 0, 0, 255]),
        ],
    );
    assert_eq!(read_marks(&f, &m, 0.58), (1, Some(1)));
    assert_eq!(read_marks(&f, &m, 0.68), (0, None));
    assert_eq!(read_marks(&f, &m, 0.78), (0, None));
}

#[test]
fn registration_and_warning_use_only_their_own_calibration() {
    let (w, h) = (360, 640);
    let (frame, mapper) = mk_frame(
        w,
        h,
        &[
            ([0.25, 0.40, 0.30, 0.50], [0, 0, 0, 255]),
            ([0.65, 0.40, 0.70, 0.50], [0, 0, 0, 255]),
        ],
    );
    let region = |corners| AnchoredRegion {
        corners,
        zone: AnchorZone::Scale,
    };
    let button = |corners, text: &str| ButtonSpec {
        region: region(corners),
        background: crate::paddock_and_evo::CARD_WHITE,
        min_coverage: 0.5,
        min_contrast: 0.5,
        expected_label: Some(text.to_owned()),
    };
    let mut layout = RaceConfirmLayout {
        kind: RaceConfirmKind::ConsecutiveWarning,
        title: region([0.1, 0.2, 0.9, 0.3]),
        streak: Some(region([0.1, 0.3, 0.9, 0.4])),
        proceed: button([0.6, 0.4, 0.8, 0.5], "proceed"),
        cancel: button([0.2, 0.4, 0.4, 0.5], "cancel"),
    };
    let mut boxes = vec![
        ocr("参赛确认", [0.1, 0.1, 0.9, 0.2], w, h),
        ocr("race", layout.title.corners, w, h),
        ocr("3", layout.streak.unwrap().corners, w, h),
        ocr("proceed", layout.proceed.region.corners, w, h),
        ocr("cancel", layout.cancel.region.corners, w, h),
    ];
    let read = |boxes: &[OcrTextBox], calibration: Option<&RaceConfirmLayout>| {
        observe_race_confirm(&frame, &mapper, boxes, calibration).unwrap()
    };
    let registration = read(&boxes, None);
    assert_eq!(registration.kind, RaceConfirmKind::Registration);
    assert_eq!(registration.proceed, None);
    assert_eq!(read(&boxes, Some(&layout)), registration);
    boxes[0].text = "连续出赛".into();
    let warning = read(&boxes, Some(&layout));
    assert_eq!(warning.kind, RaceConfirmKind::ConsecutiveWarning);
    assert_eq!(warning.displayed_title.as_deref(), Some("race"));
    assert_eq!(warning.streak, Some(3));
    assert!(warning.proceed.is_some() && warning.cancel.is_some());
    boxes.pop();
    boxes[2].text = "3 4".into();
    layout.proceed.expected_label = None;
    let unclear = read(&boxes, Some(&layout));
    assert_eq!(
        (unclear.streak, unclear.proceed, unclear.cancel),
        (None, None, None)
    );
}

#[test]
fn calibrated_race_cards_do_not_mix_marks_letters_or_rewards() {
    let (w, h) = (360, 640);
    let (frame, mapper) = mk_frame(w, h, &[]);
    let region = |corners| AnchoredRegion {
        corners,
        zone: AnchorZone::Scale,
    };
    let surface = region([0.68, 0.61, 0.72, 0.64]);
    let distance = region([0.74, 0.61, 0.78, 0.64]);
    let points = region([0.80, 0.61, 0.90, 0.64]);
    let layout = RaceDetailsLayout {
        cards: vec![RaceCardLayout {
            row: region([0.05, 0.55, 0.95, 0.65]),
            surface_grade: Some(surface),
            distance_grade: Some(distance),
            expected_points: Some(points),
        }],
    };
    let mut boxes = vec![
        ocr("赛事一览", [0.03, 0.01, 0.16, 0.03], w, h),
        ocr("返回", [0.07, 0.95, 0.17, 0.98], w, h),
        ocr(
            "大井泥地2000米（中距离）顺",
            [0.44, 0.570, 0.89, 0.590],
            w,
            h,
        ),
        ocr("A", surface.corners, w, h),
        ocr("S", distance.corners, w, h),
        ocr("40", points.corners, w, h),
    ];
    let mut list = observe_race_list(&frame, &mapper, &boxes).unwrap();
    layout.bind_cards(&mut list, &mapper, &boxes, 0.9);
    let card = &list.cards[0];
    assert_eq!(
        (
            card.surface_grade,
            card.distance_grade,
            card.expected_points
        ),
        (Some('A'), Some('S'), Some(40))
    );
    boxes.push(ocr("C", distance.corners, w, h));
    boxes.push(ocr("30", points.corners, w, h));
    layout.bind_cards(&mut list, &mapper, &boxes, 0.9);
    assert_eq!(
        (list.cards[0].distance_grade, list.cards[0].expected_points),
        (None, None)
    );
}

#[test]
fn a_weak_heading_is_backed_by_the_two_buttons_of_the_list() {
    let (w, h) = (720, 1280);
    let (frame, mapper) = mk_frame(w, h, &[]);
    let mut heading = ocr("赛事一", [0.035, 0.009, 0.108, 0.027], w, h);
    heading.confidence = 0.847;
    let boxes = vec![
        heading,
        ocr("览", [0.121, 0.009, 0.157, 0.027], w, h),
        ocr("东京草地1600米（英里）", [0.444, 0.570, 0.835, 0.591], w, h),
        ocr("预测", [0.135, 0.833, 0.249, 0.861], w, h),
        ocr("参赛计划", [0.775, 0.834, 0.901, 0.856], w, h),
        ocr("返回", [0.076, 0.950, 0.171, 0.976], w, h),
    ];
    assert_eq!(observe_race_list(&frame, &mapper, &boxes).unwrap().cards.len(), 1);
    for missing in ["预测", "参赛计划"] {
        let partial: Vec<_> = boxes.iter().filter(|b| b.text != missing).cloned().collect();
        assert!(observe_race_list(&frame, &mapper, &partial).is_none(), "{missing}");
    }
}

/// 24 December, 14:20:30: the touch still shone over 确定 when the question was read again.
#[test]
fn a_streak_question_with_a_covered_button_keeps_its_kind() {
    let (w, h) = (720, 1280);
    let (frame, mapper) = mk_frame(w, h, &[([0.24, 0.645, 0.32, 0.662], [90, 60, 40, 255])]);
    let button = |corners, text: &str| ButtonSpec {
        region: AnchoredRegion { corners, zone: AnchorZone::Scale },
        background: crate::paddock_and_evo::CARD_WHITE,
        min_coverage: 0.5,
        min_contrast: 0.3,
        expected_label: Some(text.to_owned()),
    };
    let layout = RaceConfirmLayout {
        kind: RaceConfirmKind::ConsecutiveWarning,
        title: AnchoredRegion { corners: [0.16, 0.305, 0.84, 0.4], zone: AnchorZone::Scale },
        streak: None,
        proceed: button([0.522, 0.621, 0.917, 0.684], "确定"),
        cancel: button([0.083, 0.621, 0.478, 0.684], "取消"),
    };
    let mut boxes = vec![
        ocr("连续参赛", [0.4111, 0.3109, 0.5917, 0.3383], w, h),
        ocr("9若本月选择参赛，连续参赛次数将达到3次", [0.1736, 0.3695, 0.8278, 0.3906], w, h),
        ocr("连续参赛3回合或更多，可能导致干劲低下，请注意", [0.2181, 0.5016, 0.8847, 0.5203], w, h),
        ocr("取消", [0.2236, 0.6383, 0.3389, 0.6687], w, h),
    ];
    let modal = observe_race_confirm(&frame, &mapper, &boxes, [&layout]).unwrap();
    assert_eq!((modal.kind, modal.streak), (RaceConfirmKind::ConsecutiveSummary, Some(3)));
    assert!(modal.proceed.is_none() && modal.cancel.is_some());
    // A price makes it another question.
    boxes.push(ocr("参赛费30", [0.30, 0.42, 0.60, 0.44], w, h));
    let paid = observe_race_confirm(&frame, &mapper, &boxes, [&layout]).unwrap();
    assert_eq!(paid.kind, RaceConfirmKind::ConsecutiveWarning);
}

/// The badge, its colour and the course line of the recorded debut page. A maiden
/// race has the same badge with another word.
#[test]
fn the_lime_badge_marks_a_maiden_race_with_or_without_its_word() {
    let (w, h) = (720, 1280);
    let badge = |rgb: [u8; 3]| mk_frame(w, h, &[([0.368, 0.570, 0.449, 0.589], [rgb[0], rgb[1], rgb[2], 255])]);
    let grade = |rgb, word: Option<&str>| {
        let (frame, mapper) = badge(rgb);
        let mut boxes = vec![
            ocr("赛事一览", [0.0306, 0.0063, 0.1597, 0.0281], w, h),
            ocr("返回", [0.0764, 0.9500, 0.1708, 0.9758], w, h),
            ocr("函馆草地1800米（英里）顺", [0.4458, 0.5703, 0.8611, 0.5891], w, h),
        ];
        boxes.extend(word.map(|word| ocr(word, [0.3792, 0.5711, 0.4389, 0.5891], w, h)));
        observe_race_list(&frame, &mapper, &boxes).unwrap().cards[0].grade
    };
    let lime = [146, 203, 8];
    for word in [Some("新人"), Some("零胜"), None] {
        assert_eq!(grade(lime, word), Some(ObservedRaceGrade::Maiden), "{word:?}");
    }
    assert_eq!(grade([20, 190, 100], None), Some(ObservedRaceGrade::G3));
    assert_eq!(grade([240, 190, 30], Some("OP")), Some(ObservedRaceGrade::Op));
}

#[test]
fn the_goal_line_tells_whether_the_first_win_is_missing() {
    let (w, h) = (720, 1280);
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let read = |text| observe_first_win_missing(&mapper, &[ocr(text, [0.6250, 0.0836, 0.8236, 0.1039], w, h)]);
    assert_eq!(read("参赛条件已达成！"), Some(false));
    assert_eq!(read("零胜战第1名"), Some(true));
    assert_eq!(read("剩余 300人"), None);
    // The goal itself stands above the line.
    let goal = ocr("朝日杯未来锦标赛中进入前5", [0.3306, 0.0602, 0.7056, 0.0813], w, h);
    assert_eq!(observe_first_win_missing(&mapper, &[goal]), None);
}

/// Texts of a list page on 720x1280, below its heading and its button.
fn read_page(texts: &[(&str, [f64; 4])]) -> ObservedRaceList {
    let (w, h) = (720, 1280);
    let (frame, mapper) = mk_frame(w, h, &[]);
    let mut boxes = vec![
        ocr("赛事一览", [0.0306, 0.0070, 0.1597, 0.0297], w, h),
        ocr("返回", [0.0764, 0.9500, 0.1708, 0.9758], w, h),
    ];
    boxes.extend(texts.iter().map(|&(text, corners)| ocr(text, corners, w, h)));
    observe_race_list(&frame, &mapper, &boxes).unwrap()
}

/// 24 December, 21:21:22: after the tap on the second card its course line came in two boxes.
#[test]
fn a_course_line_in_two_boxes_is_one_line() {
    let first = [
        ("船桥泥地1600米（英里）", [0.4458, 0.5695, 0.8333, 0.5906]),
        ("逆", [0.8264, 0.5711, 0.8583, 0.5875]),
        ("+8,000人", [0.4583, 0.6148, 0.6042, 0.6352]),
    ];
    let second = [
        ("维多利亚英里赛", [0.0639, 0.7156, 0.3389, 0.7406]),
        ("★草", [0.7958, 0.7195, 0.8639, 0.7438]),
        ("草地", [0.8458, 0.7219, 0.9097, 0.7406]),
        ("+10,500人", [0.4597, 0.7352, 0.6222, 0.7531]),
    ];
    let read = |course: &[(&str, [f64; 4])]| read_page(&[&first, course, &second].concat());
    let whole = read(&[("东京草地1600米（英里）逆", [0.4444, 0.6883, 0.8625, 0.7094])]);
    assert_eq!((whole.cards.len(), whole.unread_card), (2, false));
    let ground = [0.4458, 0.6898, 0.5972, 0.7102];
    for pieces in [
        // The edge of 地 is in both boxes and was read as a digit.
        [("11600米（英里）逆", [0.5778, 0.6883, 0.8625, 0.7094]), ("东京草地", ground)],
        [("1600米（英里）逆", [0.5903, 0.6883, 0.8625, 0.7094]), ("东京草地", ground)],
        [("东京", [0.4458, 0.6898, 0.5000, 0.7102]), ("草地1600米（英里）逆", [0.5139, 0.6883, 0.8625, 0.7094])],
    ] {
        let list = read(&pieces);
        assert!(!list.unread_card, "{pieces:?}");
        let facts = |list: &ObservedRaceList| list.cards.iter().map(|c| {
            (c.name_ocr.clone(), c.track_prefix.clone(), c.surface.clone(), c.distance_m, c.distance_type.clone(), c.expected_fans)
        }).collect::<Vec<_>>();
        assert_eq!(facts(&list), facts(&whole), "{pieces:?}");
    }
    // A touch covered the second half of the track.
    let half = read(&[("东", [0.4458, 0.6898, 0.4700, 0.7102]), ("草地1600米（英里）逆", [0.5139, 0.6883, 0.8625, 0.7094])]);
    assert_eq!((half.cards.len(), half.cards[1].distance_m, half.cards[1].track_prefix.as_deref()), (2, Some(1600), None));
    // No distance is made up: without a shared edge, against the printed type, or with a digit too few.
    for (number, x) in [("11600米（英里）逆", 0.6000), ("12000米（短距离）逆", 0.5778), ("600米（英里）逆", 0.5903), ("1600米", 0.5903)] {
        let list = read(&[(number, [x, 0.6883, 0.8625, 0.7094]), ("东京草地", ground)]);
        assert_eq!((list.cards.len(), list.unread_card), (1, true), "{number}");
    }
}

#[test]
fn only_a_card_wholly_inside_the_list_is_missed() {
    let fans = |y| ("+8,000人", [0.4597, y - 0.009, 0.6028, y + 0.009]);
    let course = ("东京草地1600米（英里）逆", [0.4444, 0.6133, 0.8625, 0.6344]);
    // The page after a swipe: one card between two that the edges cut.
    let cut = read_page(&[fans(0.5496), course, fans(0.6691), fans(0.7890)]);
    assert_eq!((cut.cards.len(), cut.unread_card), (1, false));
    let missed = read_page(&[fans(0.5496), fans(0.6691), fans(0.7890)]);
    assert_eq!((missed.cards.len(), missed.unread_card), (0, true));
    // Half a course line is a card too, also when its fans were not read.
    assert!(read_page(&[("东京草地", [0.4458, 0.6156, 0.5917, 0.6336])]).unread_card);
    // The mark of the suitable surface is no course line.
    assert!(!read_page(&[("★草地", [0.7931, 0.6438, 0.9111, 0.6687])]).unread_card);
}

/// Recorded on 24 December: the pressed entry button closed the page's own marks, and the two
/// cards passed for the answers of an event.
#[test]
fn a_selected_race_and_the_next_one_are_not_two_answers() {
    let list = ([0.04, 0.530, 0.95, 0.682], [250, 250, 250, 255]);
    let marks = [([0.05, 0.540, 0.10, 0.575], [140, 200, 30, 255]), ([0.05, 0.628, 0.10, 0.665], [240, 180, 30, 255])];
    let (cards, mapper) = mk_frame(360, 640, &[list, marks[0], marks[1]]);
    assert_eq!(crate::structural_screen::probe_event_choice_span(&cards, &mapper), None);
    // Between two answers the scene shows.
    let gap = ([0.04, 0.594, 0.95, 0.618], [60, 60, 80, 255]);
    let (answers, mapper) = mk_frame(360, 640, &[list, gap, marks[0], marks[1]]);
    assert_eq!(crate::structural_screen::probe_event_choice_span(&answers, &mapper), Some(3..5));
}
