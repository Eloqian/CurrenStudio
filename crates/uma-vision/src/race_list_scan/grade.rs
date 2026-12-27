//! The badge at the head of a card's course line.
use super::*;

pub(super) fn classify_grade(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    spec_ny: f64,
) -> Option<ObservedRaceGrade> {
    const BLUE: HsvRange = HsvRange { hue_deg: [195.0, 235.0], saturation: [0.45, 1.0], value: [0.50, 1.0] };
    const PINK: HsvRange = HsvRange { hue_deg: [315.0, 10.0], saturation: [0.45, 1.0], value: [0.55, 1.0] };
    const GREEN: HsvRange = HsvRange { hue_deg: [115.0, 165.0], saturation: [0.45, 1.0], value: [0.45, 1.0] };
    // The badge 新人 is drawn in (146, 203, 8).
    const LIME: HsvRange = HsvRange { hue_deg: [70.0, 90.0], saturation: [0.70, 1.0], value: [0.65, 1.0] };
    const GOLD: HsvRange = HsvRange { hue_deg: [25.0, 58.0], saturation: [0.45, 1.0], value: [0.65, 1.0] };

    let pill = [0.365, (spec_ny - 0.010).max(0.0), 0.445, (spec_ny + 0.010).min(1.0)];
    let pill_text = region_rect(mapper, pill, AnchorZone::Scale)
        .map(|r| join_ocr(boxes, r, 0.55, &[]))
        .unwrap_or_default();

    if hsv_cov(frame, mapper, pill, AnchorZone::Scale, BLUE) >= 0.35 {
        Some(ObservedRaceGrade::G1)
    } else if hsv_cov(frame, mapper, pill, AnchorZone::Scale, PINK) >= 0.35 {
        Some(ObservedRaceGrade::G2)
    } else if hsv_cov(frame, mapper, pill, AnchorZone::Scale, GREEN) >= 0.35 {
        Some(ObservedRaceGrade::G3)
    } else if hsv_cov(frame, mapper, pill, AnchorZone::Scale, LIME) >= 0.35
        || ["新人", "零胜"].iter().any(|word| pill_text.contains(word))
    {
        Some(ObservedRaceGrade::Maiden)
    } else if hsv_cov(frame, mapper, pill, AnchorZone::Scale, GOLD) >= 0.35 {
        Some(if pill_text.contains("特殊") {
            ObservedRaceGrade::Special
        } else if pill_text.to_ascii_uppercase().contains("PRE") {
            ObservedRaceGrade::PreOp
        } else {
            ObservedRaceGrade::Op
        })
    } else if pill_text.contains("特殊") {
        Some(ObservedRaceGrade::Special)
    } else if pill_text.contains("GⅢ") || pill_text.contains("GIII") || pill_text == "G3" {
        Some(ObservedRaceGrade::G3)
    } else if pill_text.contains("GⅡ") || pill_text.contains("GII") || pill_text == "G2" {
        Some(ObservedRaceGrade::G2)
    } else if pill_text.contains("GⅠ") || pill_text.contains("GI") || pill_text == "G1" {
        Some(ObservedRaceGrade::G1)
    } else {
        None
    }
}
