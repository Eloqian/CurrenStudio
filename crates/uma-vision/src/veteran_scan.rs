//! Pure-vision detector for the veteran roster and transfer flow.

use uma_core::{AnchorZone, Frame, StageRect, ViewportMapper};

use crate::color_probe::{HsvRange, hsv, samples};
use crate::region::Crop;
use crate::{AnchoredRegion, OcrTextBox, is_green_button, is_white_button};

mod factors;
mod notice;
use notice::{capacity_notice, full_redirect, hall_is_full, transfer_warning};

const HSV_SAMPLES: f32 = 512.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservedVeteranRow {
    pub name: Option<String>,
    pub target: (i32, i32),
    pub selected: bool,
    pub favorited: bool,
    pub locked_or_team: bool,
    pub rank_text: Option<String>,
    pub blue_stars: Option<u8>,
    pub red_stars: Option<u8>,
    pub blue_stat: Option<u8>,
    pub red_tag: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObservedVeteranScreen {
    FullModal {
        transfer_button: Option<(i32, i32)>,
        close_button: Option<(i32, i32)>,
    },
    RosterHub {
        transfer_entry: Option<(i32, i32)>,
        back_button: Option<(i32, i32)>,
    },
    TransferSelect {
        rows: Vec<ObservedVeteranRow>,
        global_selected_count: Option<u16>,
        confirm_transfer: Option<(i32, i32)>,
        back_button: Option<(i32, i32)>,
        scroll_down: Option<((i32, i32), (i32, i32))>,
    },
    ConfirmTransfer {
        confirm_button: (i32, i32),
        batch_count: Option<u16>,
        cancel_button: Option<(i32, i32)>,
    },
    TransferDone {
        ok_button: (i32, i32),
    },
}

impl ObservedVeteranScreen {
    pub fn subpage_tag(&self) -> u16 {
        match self {
            Self::FullModal { .. } => 0xF710,
            Self::RosterHub { .. } => 0xF711,
            Self::TransferSelect { .. } => 0xF712,
            Self::ConfirmTransfer { .. } => 0xF713,
            Self::TransferDone { .. } => 0xF714,
        }
    }
}

fn center(r: StageRect) -> (i32, i32) {
    (
        r.x.saturating_add(r.width / 2) as i32,
        r.y.saturating_add(r.height / 2) as i32,
    )
}

fn any_contains(boxes: &[OcrTextBox], min_conf: f32, needles: &[&str]) -> bool {
    boxes.iter().any(|b| {
        b.confident_text(min_conf)
            .is_some_and(|t| needles.iter().any(|n| t.contains(n)))
    })
}

fn find_btn(
    frame: &Frame,
    boxes: &[OcrTextBox],
    region: StageRect,
    labels: &[&str],
    pred: fn(&Frame, StageRect) -> bool,
) -> Option<(i32, i32)> {
    boxes
        .iter()
        .filter(|b| {
            b.centered_in(region)
                && b.confident_text(0.85).is_some_and(|t| labels.contains(&t))
                && pred(frame, b.rect_px)
        })
        .max_by_key(|b| b.rect_px.y)
        .map(|b| center(b.rect_px))
}

fn cell_stats(frame: &Frame, rect: StageRect) -> (f32, f32) {
    let Some(crop) = Crop::new(frame, rect) else {
        return (0.0, 0.0);
    };
    const GREEN_RING: HsvRange = HsvRange {
        hue_deg: [65.0, 130.0],
        saturation: [0.45, 1.0],
        value: [0.55, 1.0],
    };
    let (mut v_sum, mut green) = (0.0f32, 0usize);
    for rgb in samples(&crop) {
        let c = hsv(rgb);
        v_sum += c.v;
        green += usize::from(GREEN_RING.contains(c));
    }
    (v_sum / HSV_SAMPLES, green as f32 / HSV_SAMPLES)
}

fn fav_cov(frame: &Frame, rect: StageRect) -> f32 {
    let Some(crop) = Crop::new(frame, rect) else {
        return 0.0;
    };
    const FAV_HSV: HsvRange = HsvRange {
        hue_deg: [305.0, 55.0],
        saturation: [0.45, 1.0],
        value: [0.65, 1.0],
    };
    samples(&crop).filter(|&rgb| FAV_HSV.contains(hsv(rgb))).count() as f32 / HSV_SAMPLES
}

fn row_name(texts: &[&str]) -> Option<String> {
    let mut names = texts.iter().filter_map(|text| {
        text.strip_prefix("名字").or_else(|| text.strip_prefix("名称"))
            .map(|name| name.trim_start_matches([':', '：', ' '])).filter(|name| !name.is_empty())
    });
    let name = names.next()?;
    names.all(|other| name == other).then(|| name.to_owned())
}

fn cell_eval_rank(texts: &[&str]) -> Option<String> {
    const RANKS: &[&str] = &[
        "UD", "UE", "UF", "UG", "SS+", "SS", "S+", "S", "A+", "A", "B+", "B", "C+", "C", "D+",
        "D", "E+", "E", "F+", "F", "G+", "G",
    ];
    let mut ranks = texts.iter().copied().filter(|rank| RANKS.contains(rank));
    let first = ranks.next()?;
    ranks.all(|rank| rank == first).then(|| first.to_owned())
}

fn ratio_count(text: &str) -> Option<u16> {
    let (n, cap) = text.split_once(['/', '／'])?;
    let digits = |s: &str| {
        let s = s.trim();
        if s.bytes().all(|b| b.is_ascii_digit()) { s.parse::<u16>().ok() } else { None }
    };
    let (n, cap) = (digits(n)?, digits(cap)?);
    (cap > 0 && n <= cap).then_some(n)
}

// An unlabelled ratio in the selection footer is a batch counter. Header ratios
// are roster totals. A confirmation must supply its own, explicitly labelled count.
fn batch_count(boxes: &[OcrTextBox], selection_footer: Option<StageRect>) -> Option<u16> {
    let labels: &[&str] = if selection_footer.is_none() {
        &["确认移籍", "是否移籍", "移籍人数", "本次移籍", "移籍数量"]
    } else {
        &["已选择", "已选中", "已选", "选择人数"]
    };
    let mut found = None;
    for b in boxes {
        let Some(text) = b.confident_text(0.85) else { continue };
        let count = if let Some(rest) = labels.iter().find_map(|k| text.strip_prefix(k)) {
            let rest = rest.trim_start_matches([' ', '：', ':', '共']);
            if rest.is_empty() || rest == "中" { continue; }
            let rest = rest.trim_end_matches(['人', '名', '位', '？', '?', ' ']);
            ratio_count(rest).or_else(|| rest.parse::<u16>().ok())?
        } else if selection_footer.is_some_and(|area| b.centered_in(area)) && text.contains(['/', '／']) {
            ratio_count(text)?
        } else {
            continue;
        };
        if found.replace(count).is_some_and(|n| n != count) { return None; }
    }
    found
}

fn scan_transfer_rows(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) -> Vec<ObservedVeteranRow> {
    let Some(grid) = (AnchoredRegion {
        corners: [0.05, 0.18, 0.95, 0.78],
        zone: AnchorZone::Scale,
    })
    .pixels(mapper) else {
        return Vec::new();
    };
    let cell_w = grid.width / 3;
    let cell_h = grid.height / 3;
    let mut rows = Vec::new();
    for r in 0..3u32 {
        for c in 0..3u32 {
            let cell = StageRect {
                x: grid.x + c * cell_w,
                y: grid.y + r * cell_h,
                width: cell_w.max(12),
                height: cell_h.max(12),
            };
            let (mean_v, green_cov) = cell_stats(frame, cell);
            let local: Vec<_> = boxes.iter().filter(|b| b.centered_in(cell)).collect();
            let cell_boxes: Vec<_> = local.iter().filter_map(|b| b.confident_text(0.75)).collect();
            if mean_v < 0.30 && cell_boxes.is_empty() {
                continue;
            }
            let badge_rect = StageRect {
                x: cell.x,
                y: cell.y,
                width: (cell.width / 3).max(6),
                height: (cell.height / 4).max(6),
            };
            let favorited = fav_cov(frame, badge_rect) >= 0.10
                || cell_boxes.iter().any(|t| t.contains("收藏"));
            let locked_ocr = cell_boxes.iter().any(|t| {
                ["编成中", "锁定", "队伍", "代表", "已登录", "竞赛"]
                    .iter()
                    .any(|k| t.contains(k))
            });
            let selected = green_cov >= 0.18 || cell_boxes.iter().any(|t| t.contains("已选"));
            let rank_text = cell_eval_rank(&cell_boxes);
            let (blue_stars, blue_stat) =
                factors::read(&local, '蓝', crate::factor_scan::parse_blue_stat);
            let (red_stars, red_tag) =
                factors::read(&local, '红', crate::factor_scan::parse_red_tag);
            rows.push(ObservedVeteranRow {
                name: row_name(&cell_boxes),
                target: center(cell),
                selected,
                favorited,
                locked_or_team: mean_v < 0.20 || locked_ocr,
                rank_text,
                blue_stars,
                red_stars,
                blue_stat,
                red_tag: red_tag.map(str::to_owned),
            });
        }
    }
    rows
}

/// Detects Veteran Roster (full modal, hub, transfer select, confirm, done).
pub fn observe_veteran_screen(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) -> Option<ObservedVeteranScreen> {
    if frame.width == 0 || frame.height == 0 || boxes.is_empty() {
        return None;
    }
    let modal_r = AnchoredRegion { corners: [0.05, 0.52, 0.95, 0.90], zone: AnchorZone::Scale }.pixels(mapper)?;
    if hall_is_full(boxes) {
        return Some(ObservedVeteranScreen::FullModal { transfer_button: None, close_button: None });
    }
    let bot_left = AnchoredRegion { corners: [0.02, 0.78, 0.48, 0.98], zone: AnchorZone::Bottom }.pixels(mapper)?;
    let bot_right = AnchoredRegion { corners: [0.48, 0.78, 0.96, 0.98], zone: AnchorZone::Bottom }.pixels(mapper)?;
    let top_hdr = AnchoredRegion { corners: [0.0, 0.0, 0.95, 0.14], zone: AnchorZone::Top }.pixels(mapper)?;

    if any_contains(boxes, 0.85, &["确认移籍", "是否移籍", "移籍确认", "确定移籍"]) {
        let right_r = AnchoredRegion { corners: [0.45, 0.55, 0.95, 0.92], zone: AnchorZone::Scale }.pixels(mapper)?;
        let left_r = AnchoredRegion { corners: [0.05, 0.55, 0.55, 0.92], zone: AnchorZone::Scale }.pixels(mapper)?;
        let confirm_button = find_btn(frame, boxes, right_r, &["移籍", "确定", "决定", "OK"], is_green_button)?;
        let cancel_button = find_btn(frame, boxes, left_r, &["取消", "返回", "关闭"], is_white_button);
        return Some(ObservedVeteranScreen::ConfirmTransfer { confirm_button, cancel_button, batch_count: batch_count(boxes, None) });
    }

    let y = top_hdr.y + top_hdr.height;
    let body = StageRect { y, height: modal_r.y.saturating_sub(y), ..modal_r };
    let warning = boxes.iter().any(|b| transfer_warning(b.text.trim()));
    if boxes.iter().any(|b| b.centered_in(body)
        && matches!(b.confident_text(0.85), Some("移籍完成" | "已移籍" | "完成移籍"))) {
        // A second control or future consequence can belong to a confirmation
        // even if OCR split the warning immediately after the completion phrase.
        if warning || boxes.iter().any(|b| {
            let t = b.text.trim();
            ["无法", "不可", "不能", "确定要", "确认", "一旦", "警告", "将", "之后", "？", "?"]
                .iter().any(|cue| t.contains(cue)) || t.starts_with('后')
                || matches!(t, "返回" | "移籍" | "是")
        }) { return None; }
        let mut controls = boxes.iter().filter(|b| b.centered_in(modal_r)
            && matches!(b.text.trim(), "确定" | "关闭" | "完成" | "OK"));
        let button = controls.next()?;
        let label = button.confident_text(0.85)?;
        let valid = is_green_button(frame, button.rect_px)
            || (matches!(label, "关闭" | "确定") && is_white_button(frame, button.rect_px));
        return (valid && controls.next().is_none()).then(|| ObservedVeteranScreen::TransferDone {
            ok_button: center(button.rect_px),
        });
    }
    if boxes.iter().any(|b| b.centered_in(body) && b.confident_text(0.85).is_some_and(capacity_notice)) {
        if warning { return None; }
        return full_redirect(frame, boxes, modal_r);
    }
    // An occluded modal must not expose the hub or selection controls behind it.
    if boxes.iter().any(|b| {
        let t = b.text.trim();
        if t.starts_with("已选") || t.starts_with("选择人数") { return false; }
        if t == "取消" && b.centered_in(bot_left) && !b.centered_in(modal_r) { return false; }
        transfer_warning(t) || (b.centered_in(modal_r) && !b.centered_in(bot_right)
            && matches!(t, "确定" | "移籍" | "决定" | "OK"))
    }) {
        return None;
    }

    let hdr_is_hub = boxes.iter().any(|b| {
        b.centered_in(top_hdr)
            && b.confident_text(0.85)
                .is_some_and(|t| t.contains("殿堂优俊少女") || t.contains("殿堂一览") || t.contains("殿堂马娘"))
    });
    if hdr_is_hub {
        if warning { return None; }
        let back_button = find_btn(frame, boxes, bot_left, &["返回", "关闭"], is_white_button)?;
        let transfer_entry = find_btn(frame, boxes, bot_right, &["移籍"], is_green_button)
            .or_else(|| find_btn(frame, boxes, bot_right, &["移籍"], is_white_button));
        return Some(ObservedVeteranScreen::RosterHub { transfer_entry, back_button: Some(back_button) });
    }

    let hdr_is_transfer = boxes.iter().any(|b| {
        b.centered_in(top_hdr)
            && b.confident_text(0.85)
                .is_some_and(|t| t.contains("移籍") && !t.contains("完成"))
    });
    if hdr_is_transfer {
        let confirm_transfer = find_btn(frame, boxes, bot_right, &["移籍", "确认", "确定", "决定"], is_green_button);
        let back_button = find_btn(frame, boxes, bot_left, &["返回", "取消"], is_white_button);
        let rows = scan_transfer_rows(frame, mapper, boxes);
        // Missing scroll controls or a short grid alone do not prove exhaustion.
        // Only a visible roster total that accounts for every row can close the scan.
        let mut totals = boxes.iter().filter(|b| b.centered_in(top_hdr) && b.text.contains(['/', '／']));
        let complete = totals.next().and_then(|b| ratio_count(b.confident_text(0.85)?))
            .map(usize::from) == Some(rows.len())
            && totals.next().is_none();
        let scroll_down = (!complete).then_some((
            ((frame.width * 50 / 100) as i32, (frame.height * 70 / 100) as i32),
            ((frame.width * 50 / 100) as i32, (frame.height * 28 / 100) as i32),
        ));
        return Some(ObservedVeteranScreen::TransferSelect {
            rows,
            global_selected_count: batch_count(boxes, Some(StageRect {
                x: 0, width: frame.width, ..bot_left
            })),
            confirm_transfer,
            back_button,
            scroll_down,
        });
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use uma_core::PixelFormat;

    mod safety;

    fn mk(w: u32, h: u32, rects: &[([f64; 4], [u8; 4])]) -> (Frame, ViewportMapper) {
        let mut buf = vec![30u8; (w * h * 4) as usize];
        for (n, rgba) in rects {
            let (x0, y0) = ((n[0] * f64::from(w)) as u32, (n[1] * f64::from(h)) as u32);
            let (x1, y1) = ((n[2] * f64::from(w)) as u32, (n[3] * f64::from(h)) as u32);
            for y in y0..y1.min(h) {
                for x in x0..x1.min(w) {
                    let i = ((y * w + x) * 4) as usize;
                    buf[i..i + 4].copy_from_slice(rgba);
                }
            }
        }
        let frame = Frame { frame_id: 1, width: w, height: h, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: Arc::from(buf) };
        (frame, ViewportMapper::from_size(w, h).unwrap())
    }

    fn ocr(text: &str, n: [f64; 4], w: u32, h: u32) -> OcrTextBox {
        let (x0, y0) = ((n[0] * f64::from(w)) as u32, (n[1] * f64::from(h)) as u32);
        let (x1, y1) = ((n[2] * f64::from(w)) as u32, (n[3] * f64::from(h)) as u32);
        OcrTextBox { text: text.into(), confidence: 0.97, rect_px: StageRect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 } }
    }

    #[test]
    fn transfer_count_never_uses_capacity_or_background_selection_for_modal() {
        let label = |t| ocr(t, [0.1, 0.4, 0.9, 0.5], 720, 1280);
        let mut boxes = vec![label("310/310"), label("蓝速度2"), label("确认移籍")];
        let footer = StageRect { x: 0, y: 1000, width: 720, height: 280 };
        assert_eq!(batch_count(&boxes, Some(footer)), None);
        boxes.push(label("已选择：0人"));
        assert_eq!(batch_count(&boxes, Some(footer)), Some(0));
        boxes.push(ocr("3/50", [0.1, 0.85, 0.3, 0.91], 720, 1280));
        assert_eq!(batch_count(&boxes, Some(footer)), None);
        assert_eq!(batch_count(&boxes, None), None);
        boxes.push(label("是否移籍1名？"));
        assert_eq!(batch_count(&boxes, None), Some(1));
        boxes.push(label("本次移籍2名"));
        assert_eq!(batch_count(&boxes, None), None);
    }

    #[test]
    fn detects_all_five_veteran_screens_and_protects_favorited_or_team_cards() {
        let (w, h) = (720, 1280);
        let (f_full, m_full) = mk(w, h, &[([0.52, 0.72, 0.88, 0.79], [95, 220, 35, 255]), ([0.12, 0.72, 0.45, 0.79], [248, 248, 248, 255])]);
        let full_boxes = vec![
            ocr("殿堂优俊少女人数已达上限", [0.15, 0.35, 0.85, 0.42], w, h),
            ocr("前往移籍", [0.64, 0.73, 0.76, 0.78], w, h),
            ocr("关闭", [0.22, 0.73, 0.35, 0.78], w, h),
        ];
        assert!(matches!(observe_veteran_screen(&f_full, &m_full, &full_boxes), Some(ObservedVeteranScreen::FullModal { transfer_button: Some(_), close_button: Some(_) })));

        let (f_hub, m_hub) = mk(w, h, &[([0.55, 0.86, 0.90, 0.94], [95, 220, 35, 255]), ([0.04, 0.86, 0.35, 0.94], [248, 248, 248, 255])]);
        let hub_boxes = vec![
            ocr("殿堂优俊少女一览", [0.10, 0.03, 0.60, 0.08], w, h),
            ocr("移籍", [0.68, 0.88, 0.78, 0.92], w, h),
            ocr("返回", [0.14, 0.88, 0.24, 0.92], w, h),
        ];
        assert!(matches!(observe_veteran_screen(&f_hub, &m_hub, &hub_boxes), Some(ObservedVeteranScreen::RosterHub { transfer_entry: Some(_), back_button: Some(_) })));

        let (f_sel, m_sel) = mk(w, h, &[
            ([0.06, 0.19, 0.33, 0.36], [230, 230, 230, 255]),
            ([0.06, 0.19, 0.14, 0.23], [245, 70, 150, 255]),
            ([0.36, 0.19, 0.63, 0.36], [230, 230, 230, 255]),
            ([0.55, 0.86, 0.90, 0.94], [95, 220, 35, 255]),
            ([0.04, 0.86, 0.35, 0.94], [248, 248, 248, 255]),
        ]);
        let sel_boxes = vec![
            ocr("选择移籍", [0.25, 0.03, 0.65, 0.08], w, h),
            ocr("S+", [0.10, 0.28, 0.20, 0.32], w, h),
            ocr("编成中", [0.39, 0.29, 0.56, 0.33], w, h),
            ocr("移籍", [0.68, 0.88, 0.78, 0.92], w, h),
            ocr("返回", [0.14, 0.88, 0.24, 0.92], w, h),
        ];
        let ObservedVeteranScreen::TransferSelect { rows, .. } = observe_veteran_screen(&f_sel, &m_sel, &sel_boxes).expect("transfer select") else { panic!("expected TransferSelect"); };
        assert_eq!(rows.len(), 2);
        assert!(rows[0].favorited && rows[0].rank_text.as_deref() == Some("S+"));
        assert!(!rows[1].favorited && rows[1].locked_or_team);
        for (label, count) in [("0/50", Some(0)), ("3/50", Some(3)), ("已选择：3／50", Some(3)),
            ("51/50", None), ("0/0", None), ("3/5O", None)]
        {
            let mut boxes = sel_boxes.clone();
            boxes.push(ocr("2/350", [0.70, 0.05, 0.90, 0.08], w, h));
            boxes.push(ocr(label, [0.40, 0.83, 0.57, 0.86], w, h));
            assert!(matches!(observe_veteran_screen(&f_sel, &m_sel, &boxes),
                Some(ObservedVeteranScreen::TransferSelect { global_selected_count, scroll_down: None, .. })
                if global_selected_count == count), "{label}");
        }

        let (f_conf, m_conf) = mk(w, h, &[([0.55, 0.68, 0.88, 0.76], [95, 220, 35, 255]), ([0.12, 0.68, 0.44, 0.76], [248, 248, 248, 255])]);
        let conf_boxes = vec![
            ocr("确认移籍", [0.30, 0.32, 0.70, 0.38], w, h),
            ocr("确定", [0.66, 0.70, 0.78, 0.74], w, h),
            ocr("取消", [0.22, 0.70, 0.34, 0.74], w, h),
        ];
        assert!(matches!(observe_veteran_screen(&f_conf, &m_conf, &conf_boxes), Some(ObservedVeteranScreen::ConfirmTransfer { .. })));

        let done_boxes = vec![ocr("移籍完成", [0.30, 0.35, 0.70, 0.40], w, h), ocr("确定", [0.66, 0.70, 0.78, 0.74], w, h)];
        assert!(matches!(observe_veteran_screen(&f_conf, &m_conf, &done_boxes), Some(ObservedVeteranScreen::TransferDone { .. })));
    }
}
