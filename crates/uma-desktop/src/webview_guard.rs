//! Layer 2 WebView2 process-crash auto-recovery and browser `--app` fallback guard.

use std::process::Child;
use std::sync::{Arc, Mutex, MutexGuard};

use tauri::{AppHandle, WebviewWindow};
use tracing::{error, info, warn};

use crate::web_shell::{WebBootstrapGate, find_chromium_app_browser, spawn_browser_app_window};

const MAX_RENDERER_RELOADS: u8 = 2;
/// `capabilities/default.json` must list this label, or the new window loses its permissions.
#[cfg(windows)]
const REPLACEMENT_LABEL: &str = "main-r1";

#[derive(Debug, PartialEq, Eq)]
enum Recovery {
    Running { reloads: u8 },
    Recreating,
    Recreated,
    Fallback,
}

#[derive(Debug, PartialEq, Eq)]
enum Action {
    Reload(u8),
    Recreate,
    Fallback,
}

impl Recovery {
    // All windows share one budget. A replacement must not restart the reload loop.
    fn on_crash(&mut self, renderer: bool) -> Option<Action> {
        match self {
            Self::Running { reloads } if renderer && *reloads < MAX_RENDERER_RELOADS => {
                *reloads += 1;
                Some(Action::Reload(*reloads))
            }
            Self::Running { .. } => {
                *self = Self::Recreating;
                Some(Action::Recreate)
            }
            Self::Recreated => {
                *self = Self::Fallback;
                Some(Action::Fallback)
            }
            Self::Recreating | Self::Fallback => None,
        }
    }
}

/// Shared recovery state tracking WebView2 process crashes and optional browser fallback child.
pub struct WebViewRecoveryContext {
    base_url: String,
    bootstrap_gate: Arc<WebBootstrapGate>,
    recovery: Mutex<Recovery>,
    fallback_child: Mutex<Option<Child>>,
}

impl WebViewRecoveryContext {
    pub fn new(base_url: String, bootstrap_gate: Arc<WebBootstrapGate>) -> Self {
        Self {
            base_url,
            bootstrap_gate,
            recovery: Mutex::new(Recovery::Running { reloads: 0 }),
            fallback_child: Mutex::new(None),
        }
    }

    fn recovery(&self) -> MutexGuard<'_, Recovery> {
        self.recovery.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn is_recreating(&self) -> bool {
        *self.recovery() == Recovery::Recreating
    }

    pub fn has_fallback_child(&self) -> bool {
        self.fallback_child
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    pub fn take_fallback_child(&self) -> Option<Child> {
        self.fallback_child
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }
}

fn launch_browser_fallback(ctx: &WebViewRecoveryContext, app: &AppHandle) {
    let Some(browser) = find_chromium_app_browser() else {
        error!("WebView2 crashed repeatedly and neither Chrome nor Edge is available for fallback");
        app.exit(1);
        return;
    };
    let launch_code = ctx.bootstrap_gate.issue_launch_code();
    match spawn_browser_app_window(&browser, &ctx.base_url, &launch_code) {
        Ok(child) => {
            info!(
                browser = browser.name,
                "WebView2 recovered by switching seamlessly to standalone browser --app shell"
            );
            *ctx.fallback_child.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
            app.exit(0);
        }
        Err(err) => {
            error!(
                "Failed to spawn {} fallback --app window: {err}",
                browser.name
            );
            app.exit(1);
        }
    }
}

/// Replaces a window whose browser process is gone. Must not run inside a WebView2 callback.
#[cfg(windows)]
fn recreate_window(app: &AppHandle, ctx: &Arc<WebViewRecoveryContext>, dead_label: &str) {
    use tauri::{Manager, WebviewWindowBuilder};

    let Some(mut cfg) = app.config().app.windows.first().cloned() else {
        *ctx.recovery() = Recovery::Fallback;
        launch_browser_fallback(ctx, app);
        return;
    };
    cfg.label = REPLACEMENT_LABEL.into();
    // One that is hidden behind its icon stays hidden.
    cfg.visible = app.get_webview_window(dead_label).is_none_or(|old| old.is_visible().unwrap_or(true));
    match WebviewWindowBuilder::from_config(app, &cfg).and_then(|b| b.build()) {
        Ok(window) => {
            install_process_failed_guard(&window, app.clone(), Arc::clone(ctx));
            if let Some(old) = app.get_webview_window(dead_label) {
                let _ = old.destroy();
            }
            *ctx.recovery() = Recovery::Recreated;
            info!(new_label = %cfg.label, "Recreated WebView2 window after crash");
        }
        Err(err) => {
            warn!("WebView2 window recreation failed: {err}");
            *ctx.recovery() = Recovery::Fallback;
            launch_browser_fallback(ctx, app);
        }
    }
}

/// Attaches a native WebView2 `ProcessFailed` listener that auto-reloads, recreates once, or falls back to Chrome/Edge.
pub fn install_process_failed_guard(
    window: &WebviewWindow,
    app_handle: AppHandle,
    ctx: Arc<WebViewRecoveryContext>,
) {
    #[cfg(windows)]
    {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_PROCESS_FAILED_KIND,
            COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
            COREWEBVIEW2_PROCESS_FAILED_KIND_FRAME_RENDER_PROCESS_EXITED,
            COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
        };
        use webview2_com::ProcessFailedEventHandler;

        let dead_label = window.label().to_string();
        if let Err(err) = window.with_webview(move |platform_wv| {
            let controller = platform_wv.controller();
            // SAFETY: Runs synchronously on the WebView2 UI thread inside `with_webview`.
            let Ok(webview) = (unsafe { controller.CoreWebView2() }) else {
                warn!(label = %dead_label, "Could not obtain ICoreWebView2 for ProcessFailed guard");
                return;
            };

            let app_for_cb = app_handle.clone();
            let ctx_for_cb = Arc::clone(&ctx);
            let label_for_cb = dead_label.clone();

            let handler = ProcessFailedEventHandler::create(Box::new(move |wv_opt, args_opt| {
                let Some(args) = args_opt else { return Ok(()) };
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND(0);
                // SAFETY: The WebView2 event args are valid for this synchronous callback.
                unsafe { args.ProcessFailedKind(&mut kind)? };

                let renderer = kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                    || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_FRAME_RENDER_PROCESS_EXITED;
                if !renderer && kind != COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
                    warn!(kind = kind.0, label = %label_for_cb, "WebView2 auxiliary process failure event");
                    return Ok(());
                }

                let mut action = ctx_for_cb.recovery().on_crash(renderer);
                warn!(kind = kind.0, label = %label_for_cb, ?action, "WebView2 process exited");
                if let Some(Action::Reload(_)) = action {
                    if let Some(wv) = wv_opt {
                        // SAFETY: The event sender belongs to this WebView2 UI thread.
                        match unsafe { wv.Reload() } {
                            Ok(()) => return Ok(()),
                            Err(err) => warn!("WebView2 reload failed: {err}"),
                        }
                    }
                    action = ctx_for_cb.recovery().on_crash(false);
                }
                if action == Some(Action::Fallback) {
                    launch_browser_fallback(&ctx_for_cb, &app_for_cb);
                } else if action == Some(Action::Recreate) {
                    let app = app_for_cb.clone();
                    let ctx = Arc::clone(&ctx_for_cb);
                    let dead = label_for_cb.clone();
                    // On this thread the call would run at once, inside this callback, and creating
                    // a WebView2 there waits forever. Another thread queues it for afterwards.
                    std::thread::spawn(move || {
                        let app_main = app.clone();
                        let ctx_main = Arc::clone(&ctx);
                        if let Err(err) =
                            app.run_on_main_thread(move || recreate_window(&app_main, &ctx_main, &dead))
                        {
                            warn!("Failed to schedule WebView2 recreation on main thread: {err}");
                            *ctx.recovery() = Recovery::Fallback;
                            launch_browser_fallback(&ctx, &app);
                        }
                    });
                }
                Ok(())
            }));

            let mut token = 0i64;
            // SAFETY: Registers a live COM `ProcessFailedEventHandler` on `ICoreWebView2`.
            if let Err(err) = unsafe { webview.add_ProcessFailed(&handler, &mut token) } {
                warn!(label = %dead_label, "Failed to attach WebView2 ProcessFailed guard: {err}");
            } else {
                info!(label = %dead_label, "Attached WebView2 ProcessFailed recovery guard");
            }
        }) {
            warn!("Skipped WebView2 ProcessFailed guard attachment: {err}");
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (window, app_handle, ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn replacement_window_keeps_the_permissions() {
        let file: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
        let windows = file["windows"].as_array().unwrap();
        assert!(windows.iter().any(|label| label == REPLACEMENT_LABEL));
    }

    #[test]
    fn persistent_renderer_crashes_have_one_shared_budget() {
        let mut state = Recovery::Running { reloads: 0 };
        assert_eq!(state.on_crash(true), Some(Action::Reload(1)));
        assert_eq!(state.on_crash(true), Some(Action::Reload(2)));
        assert_eq!(state.on_crash(true), Some(Action::Recreate));
        assert_eq!(state.on_crash(false), None);
        state = Recovery::Recreated;
        assert_eq!(state.on_crash(true), Some(Action::Fallback));
        assert_eq!(state.on_crash(true), None);
    }

    #[test]
    fn browser_crash_skips_reloads_and_recreates_once() {
        let mut state = Recovery::Running { reloads: 0 };
        assert_eq!(state.on_crash(false), Some(Action::Recreate));
        state = Recovery::Recreated;
        assert_eq!(state.on_crash(false), Some(Action::Fallback));
        assert_eq!(state.on_crash(false), None);
    }
}
