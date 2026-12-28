//! The icon in the notification area that stands for the window while it is hidden.

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Window};

const ICON: &str = "hidden-window";
const OPEN: &str = "open";
const QUIT: &str = "quit";

/// The icon comes first: a hidden window without one could not be reached any more.
pub(crate) fn hide(window: &Window) -> tauri::Result<()> {
    let app = window.app_handle();
    match app.tray_by_id(ICON) {
        Some(icon) => icon.set_visible(true)?,
        None => add_icon(app)?,
    }
    window.hide()?;
    // The page only stops drawing the emulator when it is told that nobody sees it.
    for page in window.webviews() {
        page.hide()?;
    }
    Ok(())
}

/// Brings the window to the front, wherever it is.
pub(crate) fn show(app: &AppHandle) {
    let Some(window) = app.webview_windows().into_values().next() else { return };
    let _ = window.as_ref().show();
    if let Err(err) = window.show().and_then(|()| window.unminimize()).and_then(|()| window.set_focus()) {
        tracing::warn!(%err, "Could not bring the window to the front");
    } else if let Some(icon) = app.tray_by_id(ICON) {
        let _ = icon.set_visible(false);
    }
}

fn add_icon(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, OPEN, "打开窗口", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT, "退出 Curren Studio", true, None::<&str>)?;
    let mut icon = TrayIconBuilder::with_id(ICON)
        .tooltip("Curren Studio 还在运行")
        .menu(&Menu::with_items(app, &[&open, &quit])?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            OPEN => show(app),
            QUIT => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|icon, event| {
            if matches!(event, TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }) {
                show(icon.app_handle());
            }
        });
    if let Some(image) = app.default_window_icon() {
        icon = icon.icon(image.clone());
    }
    icon.build(app).map(drop)
}
