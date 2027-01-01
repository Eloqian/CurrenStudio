use super::*;

const GREEN: [u8; 4] = [125, 205, 15, 255];
const WHITE: [u8; 4] = [250; 4];

fn receipt(w: u32, h: u32, title: [u8; 4], button: [u8; 4]) -> (Frame, ViewportMapper, Vec<OcrTextBox>) {
    let (frame, mapper) = mk(w, h, &[
        ([0.01, 0.297, 0.99, 0.345], title),
        ([0.01, 0.345, 0.99, 0.705], WHITE),
        ([0.304, 0.621, 0.696, 0.683], [98, 96, 128, 255]),
        ([0.307, 0.624, 0.693, 0.679], button),
    ]);
    let boxes = vec![
        ocr("解锁角色剧情", [0.36, 0.31, 0.64, 0.336], w, h),
        ocr("角色剧情已解锁", [0.38, 0.545, 0.62, 0.566], w, h),
        ocr("前往主页", [0.42, 0.64, 0.58, 0.664], w, h),
    ];
    (frame, mapper, boxes)
}

#[test]
fn a_story_unlocked_after_training_dismisses_only_the_home_receipt() {
    for (w, h) in [(360, 640), (720, 1280), (1080, 1920)] {
        let (f, m, boxes) = receipt(w, h, GREEN, WHITE);
        let hit = UniversalScreenHit::SafeDismiss { tag: 24, tap: rect_center(boxes[2].rect_px) };
        for state in ["角色剧情已解锁", "现可解锁角色剧情"] {
            let mut labels = boxes.clone();
            labels[1].text = state.into();
            assert_eq!(classify_modal_ocr(&f, &m, &labels), Some(hit));
            assert_eq!(classify_structural_modal_ocr(&f, &m, &labels), Some(hit));
        }
    }
}

#[test]
fn a_story_title_or_white_background_alone_cannot_send_the_player_home() {
    let (w, h) = (720, 1280);
    let (frame, mapper, boxes) = receipt(w, h, GREEN, WHITE);
    let read = |f: &Frame, labels: &[OcrTextBox]| classify_modal_ocr(f, &mapper, labels);
    for i in 0..3 {
        let mut changed = boxes.clone();
        changed[i].confidence = 0.89;
        assert_eq!(read(&frame, &changed), None);
        changed[i] = boxes[i].clone();
        changed[i].rect_px.x = 40;
        assert_eq!(read(&frame, &changed), None);
        changed.remove(i);
        assert_eq!(read(&frame, &changed), None);
    }
    for veto in ["消耗", "购买", "萝卜", "取消", "是否继续", "放弃"] {
        let mut conflict = boxes.clone();
        let mut extra = ocr(veto, [0.25, 0.45, 0.44, 0.48], w, h);
        extra.confidence = 0.45;
        conflict.push(extra);
        assert_eq!(read(&frame, &conflict), None, "{veto}");
    }
    let mut conflict = boxes.clone();
    conflict.push(ocr("现可解锁角色剧情", [0.38, 0.545, 0.62, 0.566], w, h));
    assert_eq!(read(&frame, &conflict), None);
    let mut duplicate = boxes.clone();
    duplicate.push(boxes[2].clone());
    assert_eq!(read(&frame, &duplicate), None);
    for (title, button) in [(WHITE, WHITE), (GREEN, GREEN)] {
        assert_eq!(read(&receipt(w, h, title, button).0, &boxes), None);
    }
    let blank = mk(w, h, &[([0.01, 0.297, 0.99, 0.345], GREEN), ([0.01, 0.345, 0.99, 0.705], WHITE)]).0;
    assert_eq!(read(&blank, &boxes), None);
}
