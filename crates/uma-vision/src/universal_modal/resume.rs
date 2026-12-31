//! The career summary has an independent delete link above its navigation row.
use super::{
    ModalText, RESUME_CAREER_TAG, UniversalScreenHit, box_center_i32, is_green_button,
    is_white_button, unique_label,
};
use crate::{AnchoredRegion, OcrTextBox};
use uma_core::{AnchorZone, Frame, ViewportMapper};

// On a CN resume summary the white icon to the left of a stat name can be read
// as a lone ASCII "?". It is part of the header, not a question in the dialog.
fn stat_icon(mark: &OcrTextBox, boxes: &[OcrTextBox], mapper: &ViewportMapper) -> bool {
    if mark.text.trim() != "?" {
        return false;
    }
    let band = AnchoredRegion { corners: [0.16, 0.57, 0.96, 0.62], zone: AnchorZone::Center };
    let Some(header) = band.pixels(mapper).filter(|r| mark.centered_in(*r)) else { return false };
    let icon = mark.rect_px;
    boxes.iter().any(|b| {
        let r = b.rect_px;
        b.centered_in(header)
            && matches!(b.confident_text(0.90), Some("速度" | "耐力" | "力量" | "毅力" | "智力"))
            && icon.width <= r.height && icon.height <= r.height
            && (icon.y + icon.height / 2).abs_diff(r.y + r.height / 2) <= r.height / 2
            && (icon.x + icon.width..=icon.x + icon.width + r.height).contains(&r.x)
    })
}

pub(super) fn classify(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    text: &ModalText,
) -> Option<UniversalScreenHit> {
    if text.question {
        let lines: Vec<_> = boxes.iter().filter(|b| !stat_icon(b, boxes, mapper)).cloned().collect();
        if ModalText::read(&lines).question {
            return None;
        }
    }
    if text.protected
        || text.manual_lines > 1
        || super::any_contains(boxes, 0.0, &["借用", "租借", "养成模式"])
    {
        return None;
    }
    let label = |corners, labels: &[&str]| {
        let region = AnchoredRegion {
            corners,
            zone: AnchorZone::Center,
        }
        .pixels(mapper)?;
        unique_label(boxes, 0.90, |b, t| {
            b.centered_in(region) && labels.contains(&t)
        })
        .map(|b| b.rect_px)
    };
    label([0.33, 0.20, 0.67, 0.36], &["继续养成", "养成中断"])?;
    // This must account for the only manual line, including low-confidence vetoes.
    if text.manual_lines == 1 {
        label([0.74, 0.27, 0.97, 0.39], &["删除数据"])?;
    }
    let left = label([0.14, 0.60, 0.42, 0.79], &["取消"])?;
    let right = label([0.58, 0.60, 0.86, 0.79], &["继续", "继续养成", "确定"])?;
    let tap = box_center_i32(right);
    if box_center_i32(left).1.abs_diff(tap.1) > mapper.stage.height / 50
        || !is_white_button(frame, left)
        || !is_green_button(frame, right)
    {
        return None;
    }
    Some(UniversalScreenHit::SafeAdvance {
        tap,
        tag: RESUME_CAREER_TAG,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structural_screen::{classify_modal_ocr, classify_structural_modal_ocr};
    use crate::universal_modal::{classify_universal_screen, has_protected_modal_text};
    use uma_core::{PixelFormat, StageRect};

    const WHITE: [u8; 4] = [246, 246, 246, 255];
    const GREEN: [u8; 4] = [100, 220, 30, 255];

    fn panel(left: [u8; 4], right: [u8; 4]) -> Frame {
        let mut bytes = [30, 30, 30, 255].repeat(180 * 320);
        for (x, color) in [(15, left), (95, right)] {
            for y in 219..241 {
                for col in x..x + 70 {
                    let offset = 4 * (180 * y + col);
                    bytes[offset..offset + 4].copy_from_slice(&color);
                }
            }
        }
        Frame {
            frame_id: 1,
            width: 180,
            height: 320,
            captured_at_ms: 0,
            format: PixelFormat::Rgba8,
            bytes: bytes.into(),
        }
    }

    fn label(text: &str, x: u32, y: u32) -> OcrTextBox {
        OcrTextBox {
            text: text.into(),
            confidence: 0.99,
            rect_px: StageRect {
                x: x - 10,
                y: y - 4,
                width: 20,
                height: 8,
            },
        }
    }

    fn summary() -> Vec<OcrTextBox> {
        vec![
            label("继续养成", 90, 82),
            label("删除数据", 155, 100),
            label("取消", 50, 230),
            label("继续", 130, 230),
        ]
    }

    fn check(f: &Frame, boxes: &[OcrTextBox], expected: Option<UniversalScreenHit>) {
        let mapper = ViewportMapper::from_size(f.width, f.height).unwrap();
        for classify in [
            classify_universal_screen,
            classify_modal_ocr,
            classify_structural_modal_ocr,
        ] {
            assert_eq!(classify(f, &mapper, boxes), expected, "{boxes:?}");
        }
    }

    #[test]
    fn isolated_delete_link_never_licenses_any_action_except_resume() {
        let frame = panel(WHITE, GREEN);
        let mut boxes = summary();
        for title in ["继续养成", "养成中断"] {
            boxes[0].text = title.into();
            for action in ["继续", "继续养成", "确定"] {
                boxes[3].text = action.into();
                assert!(has_protected_modal_text(&boxes));
                check(
                    &frame,
                    &boxes,
                    Some(UniversalScreenHit::SafeAdvance {
                        tap: (130, 230),
                        tag: RESUME_CAREER_TAG,
                    }),
                );
            }
        }
    }

    #[test]
    fn a_running_event_banner_does_not_look_like_a_cost() {
        let frame = panel(WHITE, GREEN);
        let resume = Some(UniversalScreenHit::SafeAdvance { tap: (130, 230), tag: RESUME_CAREER_TAG });
        for (banner, expected) in [
            ("训练员技能考试挑战中！", resume), ("训练员技能考试", resume), ("技能点数", None), ("技能考试消耗", None),
        ] {
            let mut boxes = summary();
            boxes.push(label(banner, 120, 125));
            check(&frame, &boxes, expected);
        }
    }

    #[test]
    fn weak_warnings_duplicates_and_misplaced_controls_veto_resume() {
        let frame = panel(WHITE, GREEN);
        for warning in [
            "是否",
            "确认",
            "吗",
            "？",
            "?",
            "删除数据",
            "放 弃",
            "重置",
            "解散",
            "解除",
            "覆盖",
            "注销",
            "借用确认",
            "租借",
            "选择养成模式",
            "消耗",
            "充值",
        ] {
            let mut boxes = summary();
            let mut extra = label(warning, 90, 170);
            extra.confidence = 0.62;
            boxes.push(extra);
            check(&frame, &boxes, None);
        }
        for index in 0..4 {
            let mut weak = summary();
            weak[index].confidence = 0.70;
            check(&frame, &weak, None);
            let mut duplicate = summary();
            duplicate.push(duplicate[index].clone());
            check(&frame, &duplicate, None);
        }
        for bad in [
            label("删除数据", 90, 100),
            label("删除数据", 155, 230),
            label("删除数据后", 155, 100),
        ] {
            let mut boxes = summary();
            boxes[1] = bad;
            check(&frame, &boxes, None);
        }
        check(&panel(GREEN, GREEN), &summary(), None);
        check(&panel(WHITE, WHITE), &summary(), None);
        let mut boxes = summary();
        boxes[3].text = "删除数据".into();
        check(&frame, &boxes, None);
        boxes.remove(1);
        check(&frame, &boxes, None);
    }

    #[test]
    fn only_a_mark_on_the_stat_icon_can_be_noise_in_a_resume_prompt() {
        let frame = panel(WHITE, GREEN);
        let mut b = summary();
        for (i, name) in ["速度", "耐力", "力量", "毅力", "智力"].into_iter().enumerate() {
            let mut heading = label(name, 50 + i as u32 * 28, 192);
            heading.rect_px.x += 5;
            heading.rect_px.width = 10;
            b.push(heading);
        }
        let mut mark = label("?", 123, 192);
        mark.rect_px = StageRect { x: 121, y: 190, width: 4, height: 4 };
        mark.confidence = 0.84;
        b.push(mark.clone());
        let expected = Some(UniversalScreenHit::SafeAdvance { tap: (130, 230), tag: RESUME_CAREER_TAG });
        check(&frame, &b, expected);
        for warning in ["?", "？", "是否删除", "消耗", "确认", "想继续吗"] {
            let mut extra = b.clone();
            extra.push(label(warning, 80, 154));
            check(&frame, &extra, None);
        }
        b[7].text = "其他".into();
        check(&frame, &b, None);
    }

    #[test]
    fn delete_confirmation_never_authorizes_a_green_button() {
        let frame = panel(WHITE, GREEN);
        for title in ["删除数据", "继续养成"] {
            for question in ["确定要删除当前养成数据吗？", "确定删除", "是否删除", "删除养成"] {
                for action in ["删除", "确定"] {
                    let mut boxes = summary();
                    boxes[0].text = title.into();
                    boxes[3].text = action.into();
                    boxes.push(label(question, 90, 155));
                    check(&frame, &boxes, None);
                }
            }
        }
    }
}
