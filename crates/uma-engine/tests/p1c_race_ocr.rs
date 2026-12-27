//! CN race-list OCR replay. The grade comes from the rendered badge pixels.
use uma_brain::{CatalogRaceCourse, GameCatalog};
use uma_core::{Frame, PixelFormat, StageRect, ViewportMapper};
use uma_engine::match_card_to_catalog;
use uma_vision::{ObservedRaceGrade, ObservedRaceList, OcrTextBox, observe_race_list};

fn list(title: &str, banner: &str) -> ObservedRaceList {
    let mut rgba = vec![245; 360 * 640 * 4];
    for y in 364..379 {
        for x in 131..161 {
            let i = 4 * (360 * y + x);
            rgba[i..i + 4].copy_from_slice(&[20, 130, 240, 255]);
        }
    }
    let frame = Frame {
        frame_id: 1,
        captured_at_ms: 100,
        width: 360,
        height: 640,
        format: PixelFormat::Rgba8,
        bytes: rgba.into(),
    };
    let hit = |text: &str, x, y| OcrTextBox {
        text: text.into(),
        confidence: 0.96,
        rect_px: StageRect {
            x,
            y,
            width: 40,
            height: 10,
        },
    };
    let boxes = [
        // As read on the Derby page of a real career.
        hit("赛事一", 2, 5),
        hit("一览", 30, 5),
        hit("返回", 15, 604),
        hit("东京草地2400米（中距离）左", 180, 366),
        hit(title, 31, 373),
        hit(banner, 31, 390),
        hit(title, 185, 162),
        hit(banner, 185, 178),
        hit("东京草地1600米（英里）左", 180, 444),
        hit("NHK", 24, 451),
        hit("英里杯", 66, 451),
    ];
    observe_race_list(
        &frame,
        &ViewportMapper::from_size(360, 640).unwrap(),
        &boxes,
    )
    .unwrap()
}

fn course(id: u32, name: &str) -> CatalogRaceCourse {
    CatalogRaceCourse {
        id,
        name: name.into(),
        turns: vec![45, 69],
        grade: "GⅠ".into(),
        surface: "草地".into(),
        distance: 2400,
        track: "东京".into(),
        ..Default::default()
    }
}

#[test]
fn t46_japan_cup_matches_catalog_and_preserves_nhk() {
    let mut db = GameCatalog::default();
    db.set_races_for_test(vec![course(1019, "全国杯")]);
    let observed = list("全国杯", "JAPAN CUP");
    assert_eq!(observed.selected_preview_name.as_deref(), Some("全国杯"));
    assert_eq!(observed.cards[1].name_ocr, "NHK英里杯");
    let cup = &observed.cards[0];
    assert_eq!(cup.name_ocr, "全国杯");
    assert_eq!(cup.grade, Some(ObservedRaceGrade::G1));
    assert_eq!(match_card_to_catalog(cup, 46, &db), Some(1019));
}

#[test]
fn repair_needs_a_unique_scheduled_tuple_before_name_or_track_comparison() {
    let mut db = GameCatalog::default();
    db.set_races_for_test(vec![course(1019, "全国杯")]);
    for title in ["全國杯", "全国怀", "全国", "全国国杯"] {
        let mut cup = list(title, "JAPAN CUP").cards.remove(0);
        assert_eq!(match_card_to_catalog(&cup, 46, &db), Some(1019));
        assert_eq!(match_card_to_catalog(&cup, 47, &db), None);
        cup.grade = None;
        assert_eq!(match_card_to_catalog(&cup, 46, &db), None);
    }
    let mut other = course(1020, "别的杯");
    other.track = "京都".into();
    db.set_races_for_test(vec![course(1019, "全国杯"), other]);
    let mut card = list("全国怀", "JAPAN CUP").cards.remove(0);
    assert_eq!(match_card_to_catalog(&card, 46, &db), Some(1019));
    // The printed course line decides, however the artwork is read.
    card.name_ocr = "金圆".into();
    assert_eq!(match_card_to_catalog(&card, 46, &db), Some(1019));
    card.track_prefix = None;
    assert_eq!(match_card_to_catalog(&card, 46, &db), None);
}
