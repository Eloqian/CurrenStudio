#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

//! Tauri 2 desktop assembly root hosting Curren Studio EngineService, auth-guarded server, and DWM docking.

mod model_bootstrap;
mod native_message;
mod preflight;
mod previous_version;
mod save_file;
mod startup_log;
mod single_instance;
mod tray;
mod update_install;
mod web_shell;
mod webview_guard;
mod win32_dock;

use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{LogicalSize, Manager, Size, State, WebviewWindow};
use tracing::{error, info, warn};
use uma_core::AppConfig;
use uma_engine::{ArtPackSource, EngineService, load_config_file};
use uma_server::ServerSecurityConfig;
use tokio::net::TcpListener;

use preflight::PreflightReport;
use web_shell::WebBootstrapGate;
use webview_guard::WebViewRecoveryContext;
use win32_dock::{DockMode, DockOutcome};

#[derive(Serialize)]
struct BootstrapInfo {
    /// Of the program, for the page and for reports.
    version: &'static str,
    repository_url: &'static str,
    api_base_url: String,
    ws_control_url: String,
    ws_frames_url: String,
    control_token: String,
    preflight: PreflightReport,
}

struct DesktopState {
    engine: Arc<EngineService>,
    bootstrap: Arc<WebBootstrapGate>,
    base_url: String,
}

/// The same page in the player's own browser. The link works once, on this computer only.
#[tauri::command]
fn open_in_browser(state: State<'_, DesktopState>) -> Result<(), String> {
    native_message::open_url(&format!("{}/#launch={}", state.base_url, state.bootstrap.issue_launch_code()))
}

#[tauri::command]
fn get_bootstrap_info(state: State<'_, DesktopState>) -> serde_json::Value {
    state.bootstrap.info()
}

#[tauri::command]
fn open_release_page() -> Result<(), String> {
    native_message::open_url(concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/latest"))
}

#[tauri::command]
fn open_repo_url(url: String) -> Result<(), String> {
    if !uma_engine::parity_ops::allowed_notice_url(&url, env!("CARGO_PKG_REPOSITORY")) {
        return Err("只允许打开本仓库或镜像站的链接".into());
    }
    native_message::open_url(&url)
}

#[tauri::command]
fn set_hud_compact_mode(window: WebviewWindow, compact: bool) -> Result<(), String> {
    window
        .set_always_on_top(compact)
        .map_err(|e| format!("set_always_on_top failed: {e}"))?;
    let (w, h) = if compact { (400.0, 680.0) } else { (1180.0, 760.0) };
    window
        .set_size(Size::Logical(LogicalSize::new(w, h)))
        .map_err(|e| format!("set_size failed: {e}"))
}

#[tauri::command]
fn dock_window(window: WebviewWindow, state: State<'_, DesktopState>, mode: DockMode) -> DockOutcome {
    #[cfg(windows)]
    let self_hwnd = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    #[cfg(not(windows))]
    let self_hwnd = 0isize;

    let vm = match state.engine.resolve_target_instance(None) {
        Ok(vm) => vm,
        Err(err) => {
            return DockOutcome {
                ok: false,
                degraded_attach_only: false,
                mumu_hwnd: None,
                mumu_pid: None,
                mumu_move_win32_error: None,
                message: format!("无法解析目标模拟器实例: {err}"),
            };
        }
    };
    if !vm.is_android_started {
        return DockOutcome {
            ok: false,
            degraded_attach_only: false,
            mumu_hwnd: None,
            mumu_pid: vm.pid,
            mumu_move_win32_error: None,
            message: format!(
                "目标模拟器实例 #{} ({}) 未启动，拒绝操作其他实例窗口",
                vm.index,
                vm.effective_name()
            ),
        };
    }
    win32_dock::dock_windows(self_hwnd, vm.pid, vm.main_wnd.as_deref(), mode)
}

const CONFIG_NAME: &str = "curren-studio.config.json";
/// Written by the installer (tools/installer/setup.nsi). A copy without it was unpacked by hand.
const UNINSTALLER: &str = "uninstall.exe";

fn configured_data_dir() -> Option<PathBuf> {
    std::env::var("CURREN_DATA_DIR").ok()
        .filter(|dir| !dir.trim().is_empty()).map(|dir| PathBuf::from(dir.trim()))
}

fn resolve_config_path() -> PathBuf {
    if let Some(dir) = configured_data_dir() {
        return dir.join(CONFIG_NAME);
    }
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_owned));
    find_config(exe_dir.as_deref(), std::env::current_dir().ok().as_deref(), preflight::user_data_dir().as_deref())
}

/// Settings beside the program or in the current folder are honoured for an unpacked copy only. An installed one
/// always uses the user's folder: records are written beside the settings, and an update replaces the program folder.
fn find_config(exe_dir: Option<&Path>, cwd: Option<&Path>, user_dir: Option<&Path>) -> PathBuf {
    let in_dir = |dir: Option<&Path>| dir.map(|d| d.join(CONFIG_NAME));
    let user_cfg = in_dir(user_dir);
    if exe_dir.is_some_and(|dir| dir.join(UNINSTALLER).is_file())
        && let Some(path) = user_cfg
    {
        return path;
    }
    let (exe_cfg, cwd_cfg) = (in_dir(exe_dir), in_dir(cwd));
    for candidate in [&exe_cfg, &cwd_cfg, &user_cfg] {
        if let Some(p) = candidate
            && p.is_file()
        {
            return p.clone();
        }
    }
    user_cfg
        .or(exe_cfg)
        .or(cwd_cfg)
        .unwrap_or_else(|| PathBuf::from(CONFIG_NAME))
}

fn startup_config(path: &Path) -> std::io::Result<AppConfig> {
    if !path.try_exists()? {
        return Ok(AppConfig::default());
    }
    let mut cfg = load_config_file(path).map_err(std::io::Error::other)?;
    // The switch for this stop is gone, so a file that has it on would stop before every start.
    cfg.prep.stop_before_start = false;
    Ok(cfg)
}

async fn bind_loopback(port: u16) -> Result<TcpListener, String> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await.map_err(|error| {
        if error.kind() == std::io::ErrorKind::AddrInUse {
            format!("本机端口 {port} 已被占用。请关闭占用该端口的程序后再打开。")
        } else {
            format!("无法监听本机控制端口 {port}。\n{error}")
        }
    })
}

fn local_bootstrap(
    addr: SocketAddr,
    security: Arc<ServerSecurityConfig>,
    report: PreflightReport,
) -> WebBootstrapGate {
    WebBootstrapGate::new(move || {
        let config = &security;
        BootstrapInfo {
            version: env!("CARGO_PKG_VERSION"),
            repository_url: env!("CARGO_PKG_REPOSITORY"),
            api_base_url: format!("http://{addr}"),
            ws_control_url: format!("ws://{addr}/ws/control"),
            ws_frames_url: format!("ws://{addr}/ws/frames"),
            control_token: config.control_token.clone(),
            preflight: report.clone(),
        }
    })
}

type ShutdownResources = (tokio::runtime::Runtime, Arc<EngineService>);

fn finish_desktop_shutdown(slot: &Mutex<Option<ShutdownResources>>) {
    if let Some((rt, engine_cleanup)) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
        engine_cleanup.shutdown_workers();
        drop(rt);
    }
}

/// One program for each user, whatever folder holds the settings.
fn instance_root(data_root: &Path) -> PathBuf {
    preflight::user_data_dir().unwrap_or_else(|| data_root.to_owned())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let diagnostic = args.iter().any(|arg| arg == "--preflight-json" || arg == "--check-init");
    let cfg_path = resolve_config_path();
    let data_root = configured_data_dir()
        .or_else(preflight::user_data_dir)
        .unwrap_or_else(|| cfg_path.parent().unwrap_or(Path::new(".")).to_owned());
    let (kept, _instance) = if diagnostic {
        startup_log::init(None);
        (None, None)
    } else {
        let instance_root = instance_root(&data_root);
        let lock = match single_instance::acquire(&instance_root) {
            Ok(None) if single_instance::call_owner(&instance_root) => return,
            Ok(None) => single_instance::acquire_soon(&instance_root),
            taken => taken,
        };
        let lock = match lock {
            Ok(Some(lock)) => lock,
            Ok(None) => {
                native_message::show("Curren Studio 已经在运行", false);
                return;
            }
            Err(error) => {
                native_message::show(&format!("无法检查程序是否已打开。\n{error}"), true);
                std::process::exit(1);
            }
        };
        startup_log::init(Some(&data_root.join("logs")));
        info!(public_event = "Starting desktop");
        let kept = match previous_version::keep_settings(&data_root, &cfg_path, env!("CARGO_PKG_VERSION")) {
            Ok(folder) => folder,
            Err(err) => {
                warn!(%err, "Failed to back up previous version settings");
                None
            }
        };
        (kept, Some(lock))
    };
    if let Err(error) = run(&args, cfg_path, data_root, kept) {
        error!(public_event = "Desktop startup failed");
        if diagnostic {
            eprintln!("{error}");
        } else {
            native_message::show(&error, true);
        }
        std::process::exit(1);
    }
}

fn run(args: &[String], cfg_path: PathBuf, data_root: PathBuf, kept: Option<PathBuf>) -> Result<(), String> {
    let dpi_ok = win32_dock::enable_per_monitor_v2_dpi();
    let cfg = match startup_config(&cfg_path) {
        Ok(cfg) => cfg,
        Err(_) => {
            if let Some(newer) = kept
                && matches!(previous_version::restore_settings(&data_root, &cfg_path, env!("CARGO_PKG_VERSION")), Ok(true))
                && let Ok(restored) = startup_config(&cfg_path)
            {
                native_message::show(
                    &format!("你打开的是旧版本，读不了新版存的设置，已换回这个版本以前的设置。新版的设置留在：{}", newer.display()),
                    false,
                );
                restored
            } else {
                return Err(format!("设置文件读不了：{}。把它改名后再打开软件。", cfg_path.display()));
            }
        }
    };
    let control_port = cfg.server.control_api_port;

    if args.iter().any(|a| a == "--check-init") {
        println!("Curren Studio assembly root OK (control_api_port={control_port})");
        return Ok(());
    }
    if args.iter().any(|a| a == "--preflight-json") {
        let mut rep = preflight::run_preflight(dpi_ok);
        // A standalone diagnostic validates the model with the same OCR-first ordering as startup.
        let engine = EngineService::new(cfg);
        preflight::attach_resources(&engine, &mut rep);
        println!(
            "{}",
            serde_json::to_string_pretty(&rep).map_err(|error| error.to_string())?
        );
        return Ok(());
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("无法启动后台运行环境。\n{error}"))?;

    let listener = rt.block_on(bind_loopback(control_port))?;
    let bound_addr = listener.local_addr().map_err(|error| format!("无法读取本机服务地址。\n{error}"))?;
    let mut report = preflight::run_preflight(dpi_ok);
    let engine = Arc::new(EngineService::new(cfg));
    engine.set_config_path(cfg_path);
    if let Some(dir) = configured_data_dir().or_else(preflight::user_data_dir) {
        engine.set_vision_checkpoint_dir(&dir);
    }
    preflight::attach_resources(&engine, &mut report);
    match report.resolved_paths.get("vision_refs").map(PathBuf::from) {
        Some(dir) => match engine.attach_verified_vision_bundle(&dir) {
            Ok(count) => info!(public_event = "Vision references ready", count, dir = %dir.display(), "Attached verified vision references"),
            Err(err) => error!(public_event = "Vision references failed validation", %err, "Vision bundle verification or loading failed, automation disabled"),
        },
        None => error!(public_event = "Vision references missing", "Verified vision references missing, automation disabled"),
    }
    if engine.config_snapshot().ops.device_backend == uma_core::DeviceBackend::AdbFallback {
        if let Err(err) = engine.connect_configured_capture(None) {
            warn!("Auto-attach ADB capture skipped: {err}");
        } else {
            info!(public_event = "Capture connected", "Auto-attached live ADB capture worker");
        }
    } else {
        match engine.resolve_target_instance(None) {
            Ok(vm) if vm.is_android_started => {
                if let Err(err) = engine.connect_configured_capture(Some(vm.index)) {
                    warn!(instance_index = vm.index, "Auto-attach capture skipped: {err}");
                } else {
                    info!(
                        instance_index = vm.index,
                        public_event = "Capture connected",
                        "Auto-attached live capture worker"
                    );
                }
            }
            Ok(vm) => {
                info!(
                    instance_index = vm.index,
                    public_event = "Emulator not running",
                    "Target MuMu instance not running yet; skipping auto-attach"
                );
            }
            Err(err) => {
                warn!("Auto-attach MuMu disambiguation skipped: {err}");
            }
        }
    }

    engine.start_art_pack(ArtPackSource::published());

    let security = Arc::new(ServerSecurityConfig::local_random());
    info!(public_event = "Local control server listening", %bound_addr, "Curren Studio local control server active");
    let base_url = format!("http://{bound_addr}");
    let bootstrap_gate = Arc::new(local_bootstrap(bound_addr, Arc::clone(&security), report));

    let mut tauri_ctx = tauri::generate_context!();
    let shared_assets = web_shell::share_context_assets(&mut tauri_ctx);
    let api = uma_server::build_router_with_security(Arc::clone(&engine), Arc::clone(&security));
    let local = api.merge(web_shell::build_web_shell_router(
        shared_assets,
        Arc::clone(&bootstrap_gate),
        security,
    ));
    rt.spawn(async move {
        if let Err(err) = axum::serve(listener, local).await {
            warn!(public_event = "Local control server exited", %err, "Local control server exited");
        }
    });

    let shutdown_slot = Arc::new(Mutex::new(Some((rt, Arc::clone(&engine)))));
    // The browser window stays available on request, and as the last resort after repeated crashes.
    if args.iter().any(|arg| arg == "--web") {
        let browser = web_shell::find_chromium_app_browser().ok_or("没找到 Chrome 或 Edge，不能用 --web 打开。")?;
        let code = bootstrap_gate.issue_launch_code();
        let child = web_shell::spawn_browser_app_window(&browser, &base_url, &code)
            .map_err(|error| format!("无法打开浏览器窗口。\n{error}"))?;
        web_shell::wait_browser_or_ctrl_c(child);
        finish_desktop_shutdown(&shutdown_slot);
        return Ok(());
    }

    let recovery_ctx = Arc::new(WebViewRecoveryContext::new(
        base_url.clone(),
        Arc::clone(&bootstrap_gate),
    ));
    let setup_recovery = Arc::clone(&recovery_ctx);
    let (update_engine, fallback_engine, window_engine) = (Arc::clone(&engine), Arc::clone(&engine), Arc::clone(&engine));
    let run_recovery = Arc::clone(&recovery_ctx);
    let shutdown_on_exit = Arc::clone(&shutdown_slot);
    let listener: Arc<Mutex<Option<single_instance::Listener>>> = Arc::default();
    let setup_listener = Arc::clone(&listener);
    let app = tauri::Builder::default()
        .manage(DesktopState { engine, bootstrap: bootstrap_gate, base_url })
        .setup(move |app| {
            let handle = app.handle().clone();
            update_install::offer(&update_engine, move || handle.exit(0));
            let handle = app.handle().clone();
            let called = move || {
                let app = handle.clone();
                let _ = handle.run_on_main_thread(move || tray::show(&app));
            };
            match single_instance::on_second_start(&instance_root(&data_root), called) {
                Ok(listener) => *setup_listener.lock().unwrap_or_else(|e| e.into_inner()) = Some(listener),
                Err(err) => warn!(%err, "A second start cannot bring this window back"),
            }
            if let Some(win) = app.get_webview_window("main") {
                webview_guard::install_process_failed_guard(
                    &win,
                    app.handle().clone(),
                    Arc::clone(&setup_recovery),
                );
            }
            Ok(())
        })
        .on_window_event(move |window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event && window_engine.config_snapshot().ops.close_to_tray {
                api.prevent_close();
                if let Err(err) = tray::hide(window) {
                    warn!(%err, "No icon in the notification area, minimising instead");
                    let _ = window.minimize();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            open_in_browser,
            get_bootstrap_info,
            set_hud_compact_mode,
            dock_window,
            open_release_page,
            open_repo_url,
            save_file::save_json_file
        ])
        .build(tauri_ctx)
        .map_err(|error| format!("无法打开主窗口。\n{error}"))?;
    let exit_code = app.run_return(move |_, event| match event {
        tauri::RunEvent::ExitRequested { api, .. } if run_recovery.is_recreating() => {
            api.prevent_exit();
        }
        tauri::RunEvent::Exit => {
            drop(listener.lock().unwrap_or_else(|e| e.into_inner()).take());
            if !run_recovery.has_fallback_child() {
                finish_desktop_shutdown(&shutdown_on_exit);
            }
        }
        _ => {}
    });
    if let Some(child) = recovery_ctx.take_fallback_child() {
        fallback_engine.end_updates();
        web_shell::wait_browser_or_ctrl_c(child);
    }
    drop(fallback_engine);
    finish_desktop_shutdown(&shutdown_slot);
    if exit_code != 0 {
        return Err(format!("主窗口已退出，退出码为 {exit_code}。"));
    }
    Ok(())
}

#[cfg(test)]
mod startup_tests;
