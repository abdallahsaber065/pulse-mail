//! Main window lifecycle: start hidden in the tray, hide on close (fast
//! reopen) or destroy on close (smallest memory), recreate on demand.

use crate::AppState;
use serde::Serialize;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow, WebviewWindowBuilder, Window, WindowEvent};

pub const MAIN: &str = "main";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenTarget {
    pub account_id: i64,
    pub thread_id: String,
    pub message_id: Option<String>,
}

pub fn show_main(app: &AppHandle) {
    let fresh = app.get_webview_window(MAIN).is_none();
    let window = match app.get_webview_window(MAIN) {
        Some(w) => w,
        None => match create_main(app) {
            Ok(w) => {
                // A recreated window has no taskbar overlay yet.
                crate::tray::schedule_badge(app);
                w
            }
            Err(e) => {
                tracing::error!(error = %e, "could not create main window");
                return;
            }
        },
    };
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    let _ = window.emit("window-visibility", true);
    // Event-driven 24h update check when reopening the window (zero idle wakeups).
    tauri::async_runtime::spawn(crate::update::maybe_auto_check(app.clone(), true));
    // Open/reopen marker for the PLAN.md window-latency targets.
    tracing::info!(
        ms = crate::started().elapsed().as_millis() as u64,
        fresh,
        "window shown"
    );
}

fn create_main(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let conf = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == MAIN)
        .cloned()
        .expect("main window is declared in tauri.conf.json");
    WebviewWindowBuilder::from_config(app, &conf)?.visible(true).build()
}

/// Open a specific thread (from a toast click). The UI either receives the
/// event (window alive) or pulls it with `take_pending_open` on mount.
// macOS banner notifications have no button routing yet, so this is only
// called from the Windows and Linux notification paths.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn open_thread(app: &AppHandle, account_id: i64, thread_id: &str, message_id: Option<&str>) {
    let target = OpenTarget {
        account_id,
        thread_id: thread_id.into(),
        message_id: message_id.map(Into::into),
    };
    if let Some(state) = app.try_state::<AppState>() {
        *state.pending_open.lock().unwrap() = Some(target.clone());
    }
    show_main(app);
    let _ = app.emit_to(MAIN, "open-thread", target);
}

pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if window.label() != MAIN {
        return;
    }
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            let destroy = window
                .app_handle()
                .try_state::<AppState>()
                .map(|s| s.destroy_on_close.load(Ordering::Relaxed))
                .unwrap_or(false);
            if !destroy {
                api.prevent_close();
                if let Some(win) = window.app_handle().get_webview_window(MAIN) {
                    let _ = win.emit("window-visibility", false);
                    let _ = win.hide();
                } else {
                    let _ = window.hide();
                }
                schedule_idle_trim(window.app_handle());
            }
            // destroy: let it close; RunEvent::ExitRequested keeps the app alive.
        }
        WindowEvent::Focused(false) => {
            if window.is_minimized().unwrap_or(false) || !window.is_visible().unwrap_or(true) {
                let _ = window.emit("window-visibility", false);
                schedule_idle_trim(window.app_handle());
            }
        }
        WindowEvent::Focused(true) => {
            let _ = window.emit("window-visibility", true);
        }
        _ => {}
    }
}

/// After the main window stays hidden/minimized for 2 minutes, clear the
/// in-memory frame cache and ask SQLite to release spare page-cache memory.
fn schedule_idle_trim(app: &AppHandle) {
    static PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if PENDING.swap(true, Ordering::AcqRel) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(120)).await;
        PENDING.store(false, Ordering::Release);
        let still_hidden = app
            .get_webview_window(MAIN)
            .is_none_or(|w| !w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(false));
        if !still_hidden {
            return;
        }
        if let Some(state) = app.try_state::<AppState>() {
            state.render_cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
            let store = state.store.clone();
            let read_store = state.read_store.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                let _ = store.lock().unwrap_or_else(|e| e.into_inner()).shrink_memory();
                let _ = read_store.lock().unwrap_or_else(|e| e.into_inner()).shrink_memory();
            })
            .await;
        }
    });
}
