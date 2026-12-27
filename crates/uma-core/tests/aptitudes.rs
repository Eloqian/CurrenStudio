use serde_json::json;
use uma_core::{AptitudeGrade, AptitudeProvenance, AptitudeRevision, ObservedFullAptitudes, SourceEpoch};

#[test]
fn visual_grades_keep_unknowns_distinct_from_g_and_match_the_planner() {
    for (raw, letter) in (0..=7).zip(["G", "F", "E", "D", "C", "B", "A", "S"]) {
        let grade = AptitudeGrade::from_u8(raw).unwrap();
        assert_eq!(grade.as_u8(), raw);
        assert_eq!(json!(grade), letter);
    }
    assert_eq!(AptitudeGrade::from_u8(8), None);
    let reading = AptitudeRevision {
        run_id: "career".into(),
        epoch: SourceEpoch(2),
        turn: 31,
        revision: 5,
        provenance: AptitudeProvenance::VisualPrepConfirm,
        grades: ObservedFullAptitudes {
            surface: [Some(0), None],
            ..Default::default()
        },
        stale: true,
    };
    let wire = json!(reading);
    assert_eq!(wire["grades"]["surface"], json!([0, null]));
    assert_eq!(
        serde_json::from_value::<AptitudeRevision>(wire).unwrap(),
        reading
    );
}
