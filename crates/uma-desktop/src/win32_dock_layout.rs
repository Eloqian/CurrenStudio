//! Pure geometry solver for MuMu + companion HUD docking across arbitrary monitor work areas.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(self) -> i32 {
        (self.right - self.left).max(0)
    }

    pub fn height(self) -> i32 {
        (self.bottom - self.top).max(0)
    }

    pub fn contains(self, rect: Self) -> bool {
        rect.left >= self.left
            && rect.right <= self.right
            && rect.top >= self.top
            && rect.bottom <= self.bottom
            && rect.width() > 0
            && rect.height() > 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DockMode {
    Split,
    Attach,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DockOutcome {
    pub ok: bool,
    pub degraded_attach_only: bool,
    pub mumu_hwnd: Option<isize>,
    pub mumu_pid: Option<u32>,
    pub mumu_move_win32_error: Option<u32>,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DockPlan {
    pub mumu_bounds: Option<Rect>,
    pub hud_bounds: Rect,
}

pub fn compute_dock_layout(
    work: Rect,
    mumu_visual: Rect,
    mode: DockMode,
    dpi: u32,
) -> Result<DockPlan, String> {
    // Win32/DWM report physical pixels. The Tauri minimum and preferred sizes are logical.
    let physical = |logical: i32| (f64::from(logical) * f64::from(dpi) / 96.0).ceil() as i32;
    let min_w = physical(360);
    let min_h = physical(540);
    if work.width() < min_w || work.height() < min_h {
        return Err("显示器可用工作区不足以容纳 HUD 最小尺寸".to_string());
    }

    match mode {
        DockMode::Split => {
            if work.width() / 2 < min_w {
                return Err("显示器可用工作区过小，无法左右分屏贴靠".to_string());
            }
            let ideal_w = (f64::from(work.height()) * 9.0 / 16.0).round() as i32 + physical(48);
            let seam = work.left + ideal_w.clamp(min_w, work.width() - min_w);
            Ok(DockPlan {
                mumu_bounds: Some(Rect {
                    right: seam,
                    ..work
                }),
                hud_bounds: Rect { left: seam, ..work },
            })
        }
        DockMode::Attach => {
            let right_edge = mumu_visual.right.clamp(work.left, work.right);
            let left_edge = mumu_visual.left.clamp(work.left, work.right);
            let right_avail = work.right - right_edge;
            let left_avail = left_edge - work.left;
            let avail = right_avail.max(left_avail);
            if avail < min_w {
                return Err("模拟器两侧剩余空间不足，请改用一键分屏模式".to_string());
            }

            let width = avail.min(physical(760));
            let left = if right_avail >= left_avail {
                right_edge
            } else {
                left_edge - width
            };
            let height = mumu_visual.height().clamp(min_h, work.height());
            let top = mumu_visual.top.clamp(work.top, work.bottom - height);
            Ok(DockPlan {
                mumu_bounds: None,
                hud_bounds: Rect {
                    left,
                    top,
                    right: left + width,
                    bottom: top + height,
                },
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_layout_handles_standard_and_negative_monitor_coords() {
        let work = Rect {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1040,
        };
        let mumu_vis = Rect {
            left: -1800,
            top: 40,
            right: -1200,
            bottom: 980,
        };
        let split = compute_dock_layout(work, mumu_vis, DockMode::Split, 96).unwrap();
        let m = split.mumu_bounds.unwrap();
        assert_eq!(m.left, -1920);
        assert_eq!(m.right, split.hud_bounds.left);
        assert_eq!(split.hud_bounds.right, 0);

        let attach = compute_dock_layout(work, mumu_vis, DockMode::Attach, 96).unwrap();
        assert!(attach.mumu_bounds.is_none());
        assert_eq!(attach.hud_bounds.left, mumu_vis.right);
        assert!(attach.hud_bounds.right <= work.right);
    }

    #[test]
    fn dock_layout_handles_compact_bounds_without_panic() {
        let mumu_vis = Rect {
            left: 20,
            top: 20,
            right: 400,
            bottom: 440,
        };
        let split_too_narrow = Rect {
            left: 0,
            top: 0,
            right: 700,
            bottom: 900,
        };
        assert!(compute_dock_layout(split_too_narrow, mumu_vis, DockMode::Split, 96).is_err());

        let short_attach_work = Rect {
            left: 0,
            top: 0,
            right: 1200,
            bottom: 460,
        };
        assert!(compute_dock_layout(short_attach_work, mumu_vis, DockMode::Attach, 96).is_err());
    }

    #[test]
    fn scaled_minimum_is_enforced_on_both_axes() {
        let work = Rect {
            left: -1080,
            top: -810,
            right: 0,
            bottom: 0,
        };
        let anchor = Rect {
            left: -1080,
            top: -200,
            right: -540,
            bottom: 100,
        };
        for mode in [DockMode::Split, DockMode::Attach] {
            let plan = compute_dock_layout(work, anchor, mode, 144).unwrap();
            assert_eq!(plan.hud_bounds, Rect { left: -540, ..work });
            let narrow = Rect { right: -1, ..work };
            let short = Rect { bottom: -1, ..work };
            assert!(compute_dock_layout(narrow, anchor, mode, 144).is_err());
            assert!(compute_dock_layout(short, anchor, mode, 144).is_err());
        }
    }

    #[test]
    fn offscreen_anchors_are_clamped_to_the_work_area() {
        let work = Rect {
            left: 80,
            top: 40,
            right: 2000,
            bottom: 1080,
        };
        for left in [-500, 2200] {
            let anchor = Rect {
                left,
                top: 900,
                right: left + 400,
                bottom: 1250,
            };
            let hud = compute_dock_layout(work, anchor, DockMode::Attach, 120)
                .unwrap()
                .hud_bounds;
            assert_eq!((hud.width(), hud.height()), (950, 675));
            assert_eq!(hud.bottom, work.bottom);
            assert!(work.contains(hud));
            assert!(!work.contains(Rect {
                bottom: hud.bottom + 1,
                ..hud
            }));
        }
    }
}
