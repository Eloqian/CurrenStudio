//! Per-Monitor v2 DPI + DWM Win32 docking anchored strictly by MuMu PID / HWND (P1-2).

use std::ffi::c_void;
use std::mem::size_of;

use uma_engine::parse_hwnd_hex;

#[path = "win32_dock_layout.rs"]
mod layout;

pub use layout::{DockMode, DockOutcome, Rect, compute_dock_layout};

#[cfg(windows)]
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct WinRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[cfg(windows)]
#[repr(C)]
#[derive(Clone, Copy)]
struct MonitorInfo {
    cb_size: u32,
    rc_monitor: WinRect,
    rc_work: WinRect,
    dw_flags: u32,
}

#[cfg(windows)]
const DWMWA_EXTENDED_FRAME_BOUNDS: u32 = 9;
#[cfg(windows)]
const MONITOR_DEFAULTTONEAREST: u32 = 2;
#[cfg(windows)]
const SW_RESTORE: i32 = 9;
#[cfg(windows)]
const SWP_NOZORDER: u32 = 0x0004;
#[cfg(windows)]
const SWP_NOACTIVATE: u32 = 0x0010;

#[cfg(windows)]
#[link(name = "user32")]
unsafe extern "system" {
    fn SetProcessDpiAwarenessContext(value: isize) -> i32;
    fn EnumWindows(
        lp_enum_func: unsafe extern "system" fn(isize, isize) -> i32,
        l_param: isize,
    ) -> i32;
    fn IsWindow(h_wnd: isize) -> i32;
    fn IsWindowVisible(h_wnd: isize) -> i32;
    fn IsZoomed(h_wnd: isize) -> i32;
    fn IsIconic(h_wnd: isize) -> i32;
    fn ShowWindow(h_wnd: isize, n_cmd_show: i32) -> i32;
    fn GetWindowRect(h_wnd: isize, lp_rect: *mut WinRect) -> i32;
    fn GetWindowThreadProcessId(h_wnd: isize, lpdw_process_id: *mut u32) -> u32;
    fn SetWindowPos(
        h_wnd: isize,
        h_wnd_insert_after: isize,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        u_flags: u32,
    ) -> i32;
    fn MonitorFromWindow(h_wnd: isize, dw_flags: u32) -> *mut c_void;
    fn GetMonitorInfoW(h_monitor: *mut c_void, lpmi: *mut MonitorInfo) -> i32;
}

#[cfg(windows)]
#[link(name = "shcore")]
unsafe extern "system" {
    fn GetDpiForMonitor(monitor: *mut c_void, kind: i32, x: *mut u32, y: *mut u32) -> i32;
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLastError() -> u32;
}

#[cfg(windows)]
#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmGetWindowAttribute(
        hwnd: isize,
        dw_attribute: u32,
        pv_attribute: *mut c_void,
        cb_attribute: u32,
    ) -> i32;
}

/// Enables Per-Monitor v2 DPI awareness (`DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = -4`).
pub fn enable_per_monitor_v2_dpi() -> bool {
    #[cfg(windows)]
    {
        // SAFETY: Called once before any UI window creation to match DWM and Win32 pixels.
        unsafe { SetProcessDpiAwarenessContext(-4) != 0 }
    }
    #[cfg(not(windows))]
    {
        true
    }
}

#[cfg(windows)]
struct PidSearch {
    target_pid: u32,
    min_w: i32,
    min_h: i32,
    best: Option<(i64, isize)>,
}

#[cfg(windows)]
unsafe extern "system" fn enum_pid_window_cb(hwnd: isize, lparam: isize) -> i32 {
    // SAFETY: `lparam` points cleanly to stack-pinned `PidSearch` during synchronous EnumWindows.
    unsafe {
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let search = &mut *(lparam as *mut PidSearch);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != search.target_pid {
            return 1;
        }
        let mut wr = WinRect::default();
        if GetWindowRect(hwnd, &mut wr) == 0 {
            return 1;
        }
        let w = wr.right - wr.left;
        let h = wr.bottom - wr.top;
        if w < search.min_w || h < search.min_h {
            return 1;
        }
        let area = i64::from(w) * i64::from(h);
        if search.best.is_none_or(|(best_area, _)| area > best_area) {
            search.best = Some((area, hwnd));
        }
        1
    }
}

pub fn find_window_by_pid(pid: u32, min_w: i32, min_h: i32) -> Option<isize> {
    #[cfg(windows)]
    {
        let mut search = PidSearch {
            target_pid: pid,
            min_w,
            min_h,
            best: None,
        };
        // SAFETY: Synchronous EnumWindows passes pointer strictly scoped to this stack frame.
        unsafe {
            EnumWindows(enum_pid_window_cb, (&raw mut search) as isize);
        }
        search.best.map(|(_, hwnd)| hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = (pid, min_w, min_h);
        None
    }
}

pub fn find_mumu_hwnd_exact(
    target_pid: Option<u32>,
    main_wnd_hex: Option<&str>,
) -> Option<(isize, u32)> {
    #[cfg(windows)]
    {
        if let Some(hwnd) = parse_hwnd_hex(main_wnd_hex) {
            // SAFETY: Validates handle existence, visibility, and owning PID before trusting it.
            unsafe {
                if IsWindow(hwnd) != 0 && IsWindowVisible(hwnd) != 0 {
                    let mut actual_pid = 0u32;
                    GetWindowThreadProcessId(hwnd, &mut actual_pid);
                    if target_pid.is_none_or(|expected| actual_pid == expected) {
                        return Some((hwnd, actual_pid));
                    }
                }
            }
        }
        if let Some(pid) = target_pid
            && let Some(hwnd) = find_window_by_pid(pid, 220, 300)
        {
            return Some((hwnd, pid));
        }
        None
    }
    #[cfg(not(windows))]
    {
        let _ = (target_pid, main_wnd_hex);
        None
    }
}

#[cfg(windows)]
fn window_rect(hwnd: isize) -> Option<WinRect> {
    let mut rect = WinRect::default();
    // SAFETY: GetWindowRect writes to a stack-local RECT with Win32 layout.
    (unsafe { GetWindowRect(hwnd, &raw mut rect) } != 0).then_some(rect)
}

#[cfg(windows)]
fn dwm_frame(hwnd: isize) -> Option<WinRect> {
    let mut rect = WinRect::default();
    // SAFETY: The output is a stack-local RECT with its exact byte size.
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut rect).cast::<c_void>(),
            size_of::<WinRect>() as u32,
        )
    };
    (hr == 0).then_some(rect)
}

#[cfg(windows)]
fn get_dwm_insets(hwnd: isize) -> (i32, i32, i32, i32) {
    let (Some(wr), Some(ext)) = (window_rect(hwnd), dwm_frame(hwnd)) else {
        return (0, 0, 0, 0);
    };
    (
        (ext.left - wr.left).max(0),
        (ext.top - wr.top).max(0),
        (wr.right - ext.right).max(0),
        (wr.bottom - ext.bottom).max(0),
    )
}

#[cfg(windows)]
fn get_visual_rect(hwnd: isize) -> Option<Rect> {
    let rect = dwm_frame(hwnd).or_else(|| window_rect(hwnd))?;
    Some(Rect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    })
}

#[cfg(windows)]
fn monitor_work_area(hwnd: isize) -> Option<(Rect, u32)> {
    // SAFETY: Both queries use the same HMONITOR with initialized, stack-local outputs.
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if hmon.is_null() {
            return None;
        }
        let mut mi = MonitorInfo {
            cb_size: size_of::<MonitorInfo>() as u32,
            rc_monitor: WinRect::default(),
            rc_work: WinRect::default(),
            dw_flags: 0,
        };
        // MDT_EFFECTIVE_DPI (0) tracks the target monitor even when the HUD is on another.
        let (mut dpi_x, mut dpi_y) = (0, 0);
        if GetMonitorInfoW(hmon, &raw mut mi) == 0
            || GetDpiForMonitor(hmon, 0, &raw mut dpi_x, &raw mut dpi_y) != 0
            || dpi_x == 0
        {
            return None;
        }
        let work = Rect {
            left: mi.rc_work.left,
            top: mi.rc_work.top,
            right: mi.rc_work.right,
            bottom: mi.rc_work.bottom,
        };
        Some((work, dpi_x))
    }
}

#[cfg(windows)]
fn set_visual_bounds(hwnd: isize, r: Rect) -> Result<(), u32> {
    // SAFETY: Standard Win32 SetWindowPos compensating for DWM shadow insets + cross-monitor DPI recheck.
    unsafe {
        if IsZoomed(hwnd) != 0 || IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        let (il, it, ir, ib) = get_dwm_insets(hwnd);
        if SetWindowPos(
            hwnd,
            0,
            r.left - il,
            r.top - it,
            r.width() + il + ir,
            r.height() + it + ib,
            SWP_NOZORDER | SWP_NOACTIVATE,
        ) == 0
        {
            return Err(GetLastError());
        }
        let (il2, it2, ir2, ib2) = get_dwm_insets(hwnd);
        if (il2, it2, ir2, ib2) != (il, it, ir, ib)
            && SetWindowPos(
                hwnd,
                0,
                r.left - il2,
                r.top - it2,
                r.width() + il2 + ir2,
                r.height() + it2 + ib2,
                SWP_NOZORDER | SWP_NOACTIVATE,
            ) == 0
        {
            return Err(GetLastError());
        }
        Ok(())
    }
}

pub fn dock_windows(
    self_hwnd: isize,
    target_pid: Option<u32>,
    main_wnd_hex: Option<&str>,
    mode: DockMode,
) -> DockOutcome {
    #[cfg(windows)]
    {
        if self_hwnd == 0 {
            return DockOutcome {
                ok: false,
                degraded_attach_only: false,
                mumu_hwnd: None,
                mumu_pid: None,
                mumu_move_win32_error: None,
                message: "未获取到 Curren Studio 窗口句柄".to_string(),
            };
        }
        let Some((mumu_hwnd, mumu_pid)) = find_mumu_hwnd_exact(target_pid, main_wnd_hex) else {
            return DockOutcome {
                ok: false,
                degraded_attach_only: false,
                mumu_hwnd: None,
                mumu_pid: target_pid,
                mumu_move_win32_error: None,
                message: "未定位到目标 MuMu 实例窗口（按 PID/HWND 精确匹配）".to_string(),
            };
        };
        let Some((work, dpi)) = monitor_work_area(mumu_hwnd) else {
            return DockOutcome {
                ok: false,
                degraded_attach_only: false,
                mumu_hwnd: Some(mumu_hwnd),
                mumu_pid: Some(mumu_pid),
                mumu_move_win32_error: None,
                message: "无法读取目标显示器工作区或 DPI".to_string(),
            };
        };
        let Some(mumu_vis) = get_visual_rect(mumu_hwnd) else {
            return DockOutcome {
                ok: false,
                degraded_attach_only: false,
                mumu_hwnd: Some(mumu_hwnd),
                mumu_pid: Some(mumu_pid),
                mumu_move_win32_error: None,
                message: "无法读取 MuMu 窗口视觉边界".to_string(),
            };
        };
        let plan = match compute_dock_layout(work, mumu_vis, mode, dpi) {
            Ok(p) => p,
            Err(msg) => {
                return DockOutcome {
                    ok: false,
                    degraded_attach_only: false,
                    mumu_hwnd: Some(mumu_hwnd),
                    mumu_pid: Some(mumu_pid),
                    mumu_move_win32_error: None,
                    message: msg,
                };
            }
        };

        let mut degraded_err: Option<u32> = None;
        let mut hud_target = plan.hud_bounds;
        if let Some(mumu_target) = plan.mumu_bounds
            && let Err(win32_err) = set_visual_bounds(mumu_hwnd, mumu_target)
        {
            degraded_err = Some(win32_err);
            let anchor = get_visual_rect(mumu_hwnd).unwrap_or(mumu_vis);
            match compute_dock_layout(work, anchor, DockMode::Attach, dpi) {
                Ok(fallback) => hud_target = fallback.hud_bounds,
                Err(msg) => {
                    return DockOutcome {
                        ok: false,
                        degraded_attach_only: false,
                        mumu_hwnd: Some(mumu_hwnd),
                        mumu_pid: Some(mumu_pid),
                        mumu_move_win32_error: Some(win32_err),
                        message: format!(
                            "MuMu 无法移动 (win32={win32_err})，且降级贴靠失败: {msg}"
                        ),
                    };
                }
            }
        }
        if let Err(err) = set_visual_bounds(self_hwnd, hud_target) {
            return DockOutcome {
                ok: false,
                degraded_attach_only: degraded_err.is_some(),
                mumu_hwnd: Some(mumu_hwnd),
                mumu_pid: Some(mumu_pid),
                mumu_move_win32_error: degraded_err,
                message: format!("移动 Curren Studio 窗口失败 (win32={err})"),
            };
        }
        // Windows may clamp a requested size to a process-specific minimum.
        let fits = |hwnd| get_visual_rect(hwnd).is_some_and(|rect| work.contains(rect));
        if !fits(self_hwnd)
            || (plan.mumu_bounds.is_some() && degraded_err.is_none() && !fits(mumu_hwnd))
        {
            return DockOutcome {
                ok: false,
                degraded_attach_only: degraded_err.is_some(),
                mumu_hwnd: Some(mumu_hwnd),
                mumu_pid: Some(mumu_pid),
                mumu_move_win32_error: degraded_err,
                message: "无法确认停靠后的窗口边界位于显示器工作区内".to_string(),
            };
        }
        if let Some(err) = degraded_err {
            return DockOutcome {
                ok: true,
                degraded_attach_only: true,
                mumu_hwnd: Some(mumu_hwnd),
                mumu_pid: Some(mumu_pid),
                mumu_move_win32_error: Some(err),
                message: format!(
                    "MuMu 可能以更高权限运行 (win32={err})，已安全降级为仅贴靠我方 HUD"
                ),
            };
        }
        DockOutcome {
            ok: true,
            degraded_attach_only: false,
            mumu_hwnd: Some(mumu_hwnd),
            mumu_pid: Some(mumu_pid),
            mumu_move_win32_error: None,
            message: "已按 DWM 实边界完成贴靠".to_string(),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (self_hwnd, target_pid, main_wnd_hex, mode);
        DockOutcome {
            ok: false,
            degraded_attach_only: false,
            mumu_hwnd: None,
            mumu_pid: None,
            mumu_move_win32_error: None,
            message: "仅 Windows 支持 DWM 窗口停靠".to_string(),
        }
    }
}
