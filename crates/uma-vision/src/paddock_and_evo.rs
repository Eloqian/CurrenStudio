//! Pure-vision detectors for Skill Evolution (`技能进化`) and Race Entry Paddock (`更改战术`).

use uma_core::{AnchorZone, Frame, RunningStyle, StageRect, ViewportMapper};

pub use crate::evo_scan::{SkillEvolutionHit, probe_skill_evolution};
use crate::color_probe::{HsvRange, hsv, samples};
use crate::region::Crop;
use crate::{AnchoredRegion, OcrTextBox, is_green_button, is_white_button};

const HSV_SAMPLES: f32 = 512.0;
pub(crate) const CARD_WHITE: HsvRange = HsvRange { hue_deg: [0.0, 360.0], saturation: [0.0, 0.15], value: [0.90, 1.0] };

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObservedPaddock {
    PaddockView {
        current_style: RunningStyle,
        front_runners: Option<u8>,
        change_button: (i32, i32),
    },
    StyleModal {
        selected_style: Option<RunningStyle>,
        style_buttons: Vec<(RunningStyle, (i32, i32))>,
        confirm_button: (i32, i32),
    },
}

pub(crate) fn crop_cov(frame: &Frame, rect: StageRect, range: HsvRange) -> f32 {
    let Some(crop) = Crop::new(frame, rect) else {
        return 0.0;
    };
    samples(&crop).filter(|&rgb| range.contains(hsv(rgb))).count() as f32 / HSV_SAMPLES
}

/// Detects either the Paddock race-entry screen or its `"更改战术"` running-style picker modal.
pub fn observe_paddock(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    ocr: Option<&crate::OcrEngine>,
) -> Option<ObservedPaddock> {
    observe_paddock_with_markers(frame, mapper, boxes, ocr, None)
}

/// Backward-compatible four-tile calibration in Front, Pace, Late, End order.
pub fn observe_paddock_with_markers(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    ocr: Option<&crate::OcrEngine>,
    markers: Option<&[crate::ColorMarker; 4]>,
) -> Option<ObservedPaddock> {
    crate::paddock_style::observe_paddock_with_calibration(frame, mapper, boxes, ocr, markers, None)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObservedOutingModal {
    pub buttons: Vec<(usize, (i32, i32))>,
    pub is_team_submenu: bool,
    pub group_entry_tap: Option<(i32, i32)>,
    pub trainee_tap: Option<(i32, i32)>,
    pub cancel: Option<(i32, i32)>,
    /// Whether the scenario friend is on the list. Unknown while the name in any row is unread.
    pub friend_listed: Option<bool>,
    /// Her row while she can still come.
    pub friend_tap: Option<(i32, i32)>,
    /// Finished outings with her.
    pub friend_done: Option<u8>,
}

impl ObservedOutingModal {
    pub fn preferred_tap(&self) -> Option<(i32, i32)> {
        self.buttons.first().map(|(_, point)| *point)
    }
}

const FRIEND: &str = "都留岐凉花";
/// The name stands this far above the row's progress, as a part of the picture's height.
const NAME_RISE: f64 = 0.050;

/// Whether every companion is somebody else by name. A name that shares characters with hers
/// may be hers misread, so it counts as unread.
fn all_others(boxes: &[OcrTextBox], mapper: &ViewportMapper, body: StageRect) -> bool {
    let height = f64::from(mapper.stage.height);
    let middle = |b: &OcrTextBox| f64::from(b.rect_px.y) + f64::from(b.rect_px.height) / 2.0;
    let left = f64::from(mapper.stage.x) + f64::from(mapper.stage.width) * 0.30;
    // The bond label is on the line of the name, the progress label below it.
    let mut lines = boxes.iter().filter(|b| b.centered_in(body)).filter_map(|b| {
        let text = b.confident_text(0.85)?;
        if text.contains("友情槽") { Some(middle(b)) } else { text.contains("事件进度").then(|| middle(b) - NAME_RISE * height) }
    }).peekable();
    lines.peek().is_some() && lines.all(|line| boxes.iter()
        .filter(|b| f64::from(b.rect_px.x) < left && (middle(b) - line).abs() <= 0.015 * height)
        .filter_map(|b| b.confident_text(0.85))
        .any(|name| FRIEND.chars().filter(|&c| name.contains(c)).count() < 2))
}

fn friend_name(boxes: &[OcrTextBox]) -> Option<&OcrTextBox> {
    let mut names = boxes.iter().filter(|b| b.confident_text(0.85).is_some_and(|t| t.trim() == FRIEND));
    names.next().filter(|_| names.next().is_none())
}

/// A finished outing and one that is left, both in full colour.
const ARROW: [HsvRange; 2] = [
    HsvRange { hue_deg: [180.0, 215.0], saturation: [0.35, 1.0], value: [0.75, 1.0] },
    HsvRange { hue_deg: [0.0, 360.0], saturation: [0.0, 0.10], value: [0.80, 0.94] },
];
/// How much of the picture's width an arrow takes on its middle line.
const ARROW_WIDTH: [f64; 2] = [0.022, 0.050];

/// Five arrows follow the friend's name, blue for a finished outing and grey for one that is left.
/// The list is pale while it fades in or out, so only five whole arrows at equal distances count.
fn friend_progress(frame: &Frame, mapper: &ViewportMapper, name: &OcrTextBox) -> Option<u8> {
    let middle = f64::from(name.rect_px.y + name.rect_px.height / 2 - mapper.stage.y) / f64::from(mapper.stage.height);
    let y = middle + NAME_RISE;
    let line = AnchoredRegion { corners: [0.58, y - 0.003, 0.97, y + 0.003], zone: AnchorZone::Scale }.crop(frame, mapper)?;
    let (width, height) = (line.rect().width, line.rect().height);
    let columns: Vec<Option<usize>> = (0..width).map(|x| {
        ARROW.iter().position(|range| 3 * (0..height).filter(|&y| range.contains(hsv(line.rgb(x, y)))).count() as u32 >= 2 * height)
    }).collect();
    let share = |n: usize| n as f64 / f64::from(mapper.stage.width);
    let (mut x, mut arrows) = (0, Vec::new());
    for run in columns.chunk_by(|a, b| a == b) {
        if let Some(kind) = run[0].filter(|_| (ARROW_WIDTH[0]..=ARROW_WIDTH[1]).contains(&share(run.len()))) {
            arrows.push((share(2 * x + run.len()) / 2.0, kind == 0));
        }
        x += run.len();
    }
    let arrows: [(f64, bool); 5] = arrows.try_into().ok()?;
    let step = (arrows[4].0 - arrows[0].0) / 4.0;
    let even = arrows.windows(2).all(|pair| (pair[1].0 - pair[0].0 - step).abs() <= 0.1 * step);
    // Steps finish from left to right.
    let count = arrows.iter().take_while(|(_, done)| *done).count();
    (even && !arrows[count..].iter().any(|(_, done)| *done)).then_some(count as u8)
}

/// Detects `"外出"` / `"外出团队"` / `"选择外出角色"` modals, mapping Layer 1 and Layer 2 separately.
pub fn probe_outing_modal(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) -> Option<ObservedOutingModal> {
    let has_text = |r, labels: &[&str], check: fn(&Frame, StageRect) -> bool| {
        boxes.iter().any(|b| b.centered_in(r) && b.confident_text(0.90).is_some_and(|t| labels.contains(&t)) && check(frame, b.rect_px))
    };
    let box_region = |c: [f64; 4]| AnchoredRegion { corners: c, zone: AnchorZone::Scale }.pixels(mapper);
    let modal_layout = (box_region([0.20, 0.14, 0.80, 0.34])?, box_region([0.25, 0.64, 0.75, 0.80])?, box_region([0.15, 0.28, 0.94, 0.64])?);
    let full_layout = (box_region([0.18, 0.02, 0.82, 0.14])?, box_region([0.25, 0.84, 0.75, 0.97])?, box_region([0.15, 0.08, 0.94, 0.82])?);
    let (body_r, is_team_submenu) = if has_text(full_layout.0, &["选择外出角色"], is_green_button)
        && has_text(full_layout.1, &["取消"], is_white_button)
    {
        (full_layout.2, true)
    } else if has_text(modal_layout.0, &["外出", "选择外出对象", "外出团队"], is_green_button)
        && has_text(modal_layout.1, &["取消"], is_white_button)
    {
        (modal_layout.2, has_text(modal_layout.0, &["外出团队"], is_green_button))
    } else {
        return None;
    };

    let cancel = boxes.iter().find(|b| b.centered_in(modal_layout.1) && b.confident_text(0.90) == Some("取消")
            && is_white_button(frame, b.rect_px))
        .map(|b| ((b.rect_px.x + b.rect_px.width / 2) as i32, (b.rect_px.y + b.rect_px.height / 2) as i32));
    let sh = mapper.stage.height;
    let cx_left = mapper.stage.x + (f64::from(mapper.stage.width) * 0.38) as u32;
    let cx_right = mapper.stage.x + (f64::from(mapper.stage.width) * 0.62) as u32;
    let is_active_row = |tap_y: u32| -> bool {
        let half_h = (sh * 25 / 1000).max(4);
        let (y0, y1) = (tap_y.saturating_sub(half_h), tap_y.saturating_add(half_h).min(frame.height));
        let rect = StageRect { x: cx_left, y: y0, width: cx_right.saturating_sub(cx_left).max(1), height: y1.saturating_sub(y0).max(1) };
        let locked = boxes.iter().any(|b| {
            (b.rect_px.y + b.rect_px.height / 2).abs_diff(tap_y) <= sh * 6 / 100
                && b.confident_text(0.85).is_some_and(|t| ["已完成", "已结束", "已完结", "事件完成", "解锁", "完成团体"].iter().any(|m| t.contains(m)))
        });
        !locked && crop_cov(frame, rect, CARD_WHITE) >= 0.25
    };

    let tap_x = (mapper.stage.x + mapper.stage.width / 2) as i32;
    let min_sep = (sh * 8 / 100).max(16);
    let mut buttons: Vec<(usize, (i32, i32))> = Vec::new();
    let mut trainee_tap = None;
    if is_team_submenu {
        return None;
    }
    let mut ys: Vec<u32> = Vec::new();
    for (marker, bias, sep) in [("事件进度", sh * 2 / 100, min_sep), ("友情槽", 0, sh * 6 / 100)] {
        for b in boxes {
            if b.centered_in(body_r) && b.confident_text(0.85).is_some_and(|t| t.contains(marker)) {
                let tap_y = (b.rect_px.y + b.rect_px.height / 2).saturating_sub(bias);
                if is_active_row(tap_y) && ys.iter().all(|&py| py.abs_diff(tap_y) >= sep) {
                    ys.push(tap_y);
                }
            }
        }
    }
    ys.sort_unstable();
    buttons.extend(ys.into_iter().enumerate().map(|(i, y)| (i, (tap_x, y as i32))));
    let group_entry_tap = buttons.first().map(|(_, p)| *p);
    let friend = friend_name(boxes);
    let friend_listed = if friend.is_some() { Some(true) } else { all_others(boxes, mapper, body_r).then_some(false) };
    let friend_tap = friend.and_then(|name| {
        let y = name.rect_px.y + name.rect_px.height / 2;
        buttons.iter().map(|&(_, p)| p).find(|p| y.abs_diff(p.1 as u32) <= sh * 6 / 100)
    });
    if let Some(trainee) = boxes.iter().find(|b| {
        b.centered_in(body_r)
            && b.confident_text(0.85).is_some_and(|t| t.contains("养成中优俊少女"))
            && is_active_row(b.rect_px.y + b.rect_px.height / 2)
    }) {
        let pt = (tap_x, (trainee.rect_px.y + trainee.rect_px.height / 2) as i32);
        trainee_tap = Some(pt);
        buttons.push((buttons.len(), pt));
    }
    (!buttons.is_empty()).then_some(ObservedOutingModal {
        buttons, is_team_submenu, group_entry_tap, trainee_tap, cancel,
        friend_listed, friend_tap,
        friend_done: friend.and_then(|name| friend_progress(frame, mapper, name)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use uma_core::PixelFormat;

    fn mk(w: u32, h: u32, paints: &[([f64; 4], [u8; 4])]) -> (Frame, ViewportMapper) {
        let mut bytes = vec![120u8; (w * h * 4) as usize];
        for (n, rgba) in paints {
            let (x0, y0) = ((n[0] * f64::from(w)) as u32, (n[1] * f64::from(h)) as u32);
            let (x1, y1) = ((n[2] * f64::from(w)) as u32, (n[3] * f64::from(h)) as u32);
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    bytes[i..i + 4].copy_from_slice(rgba);
                }
            }
        }
        (
            Frame { frame_id: 1, width: w, height: h, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: Arc::from(bytes) },
            ViewportMapper::from_size(w, h).unwrap(),
        )
    }

    fn ocr(text: &str, n: [f64; 4], w: u32, h: u32) -> OcrTextBox {
        let (x0, y0) = ((n[0] * f64::from(w)) as u32, (n[1] * f64::from(h)) as u32);
        let (x1, y1) = ((n[2] * f64::from(w)) as u32, (n[3] * f64::from(h)) as u32);
        OcrTextBox { text: text.into(), confidence: 0.99, rect_px: StageRect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 } }
    }

    /// Colours as recorded: in full, and of a list that is still fading in with four finished outings.
    #[test]
    fn only_five_whole_arrows_in_full_colour_tell_the_finished_outings() {
        const DONE: [u8; 4] = [60, 195, 255, 255];
        const LEFT: [u8; 4] = [231, 227, 223, 255];
        const WHITE: [u8; 4] = [250, 250, 250, 255];
        let read = |w: u32, h: u32, arrows: &[([u8; 4], f64)]| {
            let mut paints = vec![([0.0, 0.34, 1.0, 0.42], WHITE)];
            paints.extend(arrows.iter().enumerate().map(|(i, &(colour, width))| {
                let x = 0.624 + i as f64 * 0.0703;
                ([x - width / 2.0, 0.355, x + width / 2.0, 0.39], colour)
            }));
            let (frame, mapper) = mk(w, h, &paints);
            friend_progress(&frame, &mapper, &ocr("都留岐凉花", [0.22, 0.312, 0.39, 0.332], w, h))
        };
        for (w, h) in [(720, 1280), (1080, 1920), (1440, 2560)] {
            for done in 0..=5 {
                let arrows: Vec<_> = (0..5).map(|i| (if i < done { DONE } else { LEFT }, 0.036)).collect();
                assert_eq!(read(w, h, &arrows), Some(done as u8), "{w}x{h}");
            }
        }
        let pale = ([223, 240, 247, 255], 0.036);
        let (done, left) = ((DONE, 0.036), (LEFT, 0.036));
        for (name, arrows) in [
            ("fading in", vec![pale, pale, pale, pale, ([247, 246, 246, 255], 0.036)]),
            ("one is pale", vec![done, done, pale, left, left]),
            ("one is missing", vec![done, done, left, left]),
            ("one is covered in part", vec![done, (DONE, 0.012), left, left, left]),
            ("out of order", vec![done, left, done, left, left]),
        ] {
            assert_eq!(read(720, 1280, &arrows), None, "{name}");
        }
    }

    #[test]
    fn skill_evolution_and_paddock_modal_detect_cleanly() {
        let (w, h) = (720, 1280);
        let (f, m) = mk(w, h, &[
            ([0.06, 0.30, 0.13, 0.36], [248, 248, 248, 255]),
            ([0.08, 0.88, 0.45, 0.95], [248, 248, 248, 255]),
        ]);
        let evo_boxes = vec![
            ocr("技能进化", [0.35, 0.03, 0.65, 0.06], w, h),
            ocr("全身全灵进化", [0.22, 0.31, 0.55, 0.34], w, h),
            ocr("跳过", [0.20, 0.90, 0.32, 0.93], w, h),
        ];
        assert!(matches!(probe_skill_evolution(&f, &m, &evo_boxes), Some(SkillEvolutionHit::SelectOption(_))));

        let (fm, mm) = mk(w, h, &[([0.55, 0.68, 0.90, 0.75], [90, 220, 30, 255])]);
        let modal_boxes = vec![
            ocr("更改战术", [0.35, 0.34, 0.65, 0.38], w, h),
            ocr("后追", [0.12, 0.58, 0.22, 0.62], w, h),
            ocr("居中", [0.32, 0.58, 0.42, 0.62], w, h),
            ocr("跟前", [0.54, 0.58, 0.64, 0.62], w, h),
            ocr("领跑", [0.76, 0.58, 0.86, 0.62], w, h),
            ocr("确定", [0.66, 0.70, 0.78, 0.73], w, h),
        ];
        assert!(matches!(observe_paddock(&fm, &mm, &modal_boxes, None), Some(ObservedPaddock::StyleModal { selected_style: None, .. })));

        let marker = |corners| crate::ColorMarker {
            region: AnchoredRegion { corners, zone: AnchorZone::Scale },
            present: HsvRange { hue_deg: [65.0, 125.0], saturation: [0.45, 1.0], value: [0.65, 1.0] },
            absent: HsvRange { hue_deg: [0.0, 360.0], saturation: [0.0, 0.15], value: [0.0, 0.5] },
        };
        let off = marker([0.12, 0.58, 0.22, 0.62]);
        let on = marker([0.66, 0.70, 0.78, 0.73]);
        let selected = |markers| match observe_paddock_with_markers(&fm, &mm, &modal_boxes, None, Some(&markers)) {
            Some(ObservedPaddock::StyleModal { selected_style, .. }) => selected_style,
            _ => panic!("style modal expected"),
        };
        assert_eq!(selected([off, on, off, off]), Some(RunningStyle::Pace));
        assert_eq!(selected([off, on, on, off]), None);
        assert_eq!(selected([off; 4]), None);

        let (fo, mo) = mk(w, h, &[
            ([0.04, 0.23, 0.96, 0.28], [120, 210, 20, 255]),
            ([0.30, 0.30, 0.90, 0.40], [255, 255, 255, 255]),
            ([0.30, 0.43, 0.90, 0.52], [255, 255, 255, 255]),
            ([0.30, 0.70, 0.70, 0.74], [248, 248, 250, 255]),
        ]);
        let mut ob = vec![
            ocr("外出", [0.45, 0.24, 0.55, 0.27], w, h),
            ocr("事件进度", [0.33, 0.36, 0.46, 0.38], w, h),
            ocr("养成中优俊少女", [0.71, 0.45, 0.92, 0.48], w, h),
            ocr("取消", [0.44, 0.70, 0.56, 0.73], w, h),
        ];
        let hit1 = probe_outing_modal(&fo, &mo, &ob).expect("active friend outing");
        assert_eq!(hit1.buttons.len(), 2);
        assert!(hit1.cancel.unwrap().1 > hit1.trainee_tap.unwrap().1);
        assert!(hit1.preferred_tap().unwrap().1 < 500, "picks row 0 friend: {:?}", hit1.preferred_tap());
        assert_eq!((hit1.friend_listed, hit1.friend_tap), (None, None), "the name is unread");
        // As measured on a recorded list.
        for (name, listed) in [("都留岐凉花", Some(true)), ("骏川手纲", Some(false)), ("都留岐原花", None)] {
            ob.push(ocr(name, [0.22, 0.31, 0.39, 0.33], w, h));
            let seen = probe_outing_modal(&fo, &mo, &ob).unwrap();
            assert_eq!((seen.friend_listed, seen.friend_tap), (listed, hit1.group_entry_tap.filter(|_| listed == Some(true))), "{name}");
            ob.pop();
        }
        // Two companions, and only one of the names was read.
        ob.push(ocr("骏川手纲", [0.22, 0.31, 0.39, 0.33], w, h));
        ob.push(ocr("事件进度", [0.33, 0.48, 0.46, 0.50], w, h));
        assert_eq!(probe_outing_modal(&fo, &mo, &ob).unwrap().friend_listed, None);
        ob.truncate(4);
        ob.push(ocr("事件已完成", [0.70, 0.36, 0.88, 0.38], w, h));
        let hit2 = probe_outing_modal(&fo, &mo, &ob).expect("trainee fallback");
        assert!(hit2.preferred_tap().unwrap().1 > 550, "falls back to row 1 trainee: {:?}", hit2.preferred_tap());

        ob[1].text = "help".into();
        ob[2].text = "description".into();
        ob.pop();
        assert!(probe_outing_modal(&fo, &mo, &ob).is_none());
        ob[2].text = "养成中优俊少女".into();
        let trainee = probe_outing_modal(&fo, &mo, &ob).expect("trainee only");
        assert_eq!(trainee.preferred_tap(), trainee.trainee_tap);
        assert!(trainee.group_entry_tap.is_none());

        // Modal-height 技能进化 confirm and 外出团队 team-card sub-picker.
        let (fe, me) = mk(w, h, &[([0.55, 0.63, 0.90, 0.70], [100, 220, 30, 255])]);
        let evo_modal = vec![
            ocr("技能进化", [0.35, 0.30, 0.65, 0.34], w, h),
            ocr("确定", [0.65, 0.64, 0.80, 0.68], w, h),
        ];
        assert!(matches!(probe_skill_evolution(&fe, &me, &evo_modal), Some(SkillEvolutionHit::Confirm(_))));

        let (ft, mt) = mk(w, h, &[
            ([0.25, 0.17, 0.75, 0.22], [120, 210, 20, 255]),
            ([0.30, 0.32, 0.90, 0.41], [255, 255, 255, 255]),
            ([0.30, 0.70, 0.70, 0.74], [248, 248, 250, 255]),
        ]);
        let team_sub = vec![
            ocr("外出团队", [0.40, 0.18, 0.60, 0.21], w, h),
            ocr("秋川弥生", [0.35, 0.35, 0.55, 0.38], w, h),
            ocr("取消", [0.44, 0.70, 0.56, 0.73], w, h),
        ];
        assert!(probe_outing_modal(&ft, &mt, &team_sub).is_none());

        // Full-height Layer 2 选择外出角色 is a submenu and cannot identify a UAF outing partner.
        let (fg_lock, mg_lock) = mk(w, h, &[
            ([0.20, 0.02, 0.80, 0.08], [120, 210, 20, 255]),
            ([0.30, 0.21, 0.90, 0.29], [255, 255, 255, 255]),
            ([0.30, 0.32, 0.90, 0.40], [255, 255, 255, 255]),
            ([0.30, 0.90, 0.70, 0.94], [248, 248, 250, 255]),
        ]);
        let submenu = vec![
            ocr("选择外出角色", [0.35, 0.03, 0.65, 0.06], w, h),
            ocr("达利阿拉伯", [0.22, 0.10, 0.44, 0.13], w, h),
            ocr("事件完成", [0.68, 0.13, 0.86, 0.16], w, h),
            ocr("高多芬柏布", [0.22, 0.21, 0.44, 0.24], w, h),
            ocr("拜耶尔土耳其", [0.22, 0.32, 0.46, 0.35], w, h),
            ocr("引领众人的始祖", [0.22, 0.44, 0.50, 0.47], w, h),
            ocr("完成团体的所有事件", [0.28, 0.47, 0.68, 0.49], w, h),
            ocr("即可解锁", [0.40, 0.49, 0.58, 0.51], w, h),
            ocr("取消", [0.44, 0.91, 0.56, 0.94], w, h),
        ];
        assert!(probe_outing_modal(&fg_lock, &mg_lock, &submenu).is_none());
    }
}
