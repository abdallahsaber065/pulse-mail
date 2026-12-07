//! System tray: left click opens the window, menu offers Sync now / Quit.
//! Also keeps the unread badge (tray dot + tooltip, taskbar overlay) current.

use crate::AppState;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Listener, Manager};

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Pulse Mail", true, None::<&str>)?;
    let sync = MenuItem::with_id(app, "sync", "Check mail now", true, None::<&str>)?;
    let update_item = MenuItem::with_id(app, "update", "Check for updates", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &sync, &update_item, &sep, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("Pulse Mail")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => crate::window::show_main(app),
            "sync" => sync_now(app),
            "update" => open_update_from_tray(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                crate::window::show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;

    // Keep tray update label synced with update state transitions.
    let update_menu_item = update_item.clone();
    app.listen("update-state", move |ev| {
        if let Ok(state) = serde_json::from_str::<serde_json::Value>(ev.payload()) {
            let phase = state.get("phase").and_then(|v| v.as_str()).unwrap_or("");
            let ver = state.get("version").and_then(|v| v.as_str()).unwrap_or("");
            let label = match phase {
                "ready" if !ver.is_empty() => format!("Restart to update (v{ver})"),
                "available" if !ver.is_empty() => format!("Update available (v{ver})"),
                "downloading" => "Downloading update…".into(),
                _ => "Check for updates".into(),
            };
            let _ = update_menu_item.set_text(label);
        }
    });

    // Refresh the badge whenever mail or counts change (debounced), and once at start.
    let h = app.clone();
    app.listen("mail-updated", move |_| schedule_badge(&h));
    let h2 = app.clone();
    app.listen("counts-updated", move |_| schedule_badge(&h2));
    schedule_badge(app);
    Ok(())
}

fn open_update_from_tray(app: &AppHandle) {
    crate::window::show_main(app);
    let _ = app.emit_to(crate::window::MAIN, "open-update", ());
}

static BADGE_PENDING: AtomicBool = AtomicBool::new(false);

/// Coalesce bursts of `mail-updated` / `counts-updated` into one badge refresh 400 ms later.
pub fn schedule_badge(app: &AppHandle) {
    if BADGE_PENDING.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        BADGE_PENDING.store(false, Ordering::SeqCst);
        update_badge(&app).await;
    });
}

async fn update_badge(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let read_store = state.read_store.clone();
    let Ok((counts, accounts)) = tauri::async_runtime::spawn_blocking(move || {
        let store = read_store.lock().unwrap_or_else(|e| e.into_inner());
        (
            store.inbox_unread().unwrap_or_default(),
            store.accounts().unwrap_or_default(),
        )
    })
    .await
    else {
        return;
    };
    let total: i64 = counts.iter().map(|(_, n)| n).sum();
    let per: Vec<(String, i64)> = accounts
        .iter()
        .map(|a| {
            (
                a.email.clone(),
                counts.iter().find(|(id, _)| *id == a.id).map(|c| c.1).unwrap_or(0),
            )
        })
        .collect();

    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(crate::badge::tooltip(total, &per)));
        if let Some(icon) = app.default_window_icon() {
            let img = if total > 0 {
                let rgba = crate::badge::with_dot(icon.rgba(), icon.width(), icon.height());
                Image::new_owned(rgba, icon.width(), icon.height())
            } else {
                icon.clone()
            };
            let _ = tray.set_icon(Some(img));
        }
    }
    #[cfg(target_os = "windows")]
    if let Some(win) = app.get_webview_window("main") {
        let overlay = crate::badge::overlay(total).map(|(rgba, w, h)| Image::new_owned(rgba, w, h));
        let _ = win.set_overlay_icon(overlay);
    }
    #[cfg(target_os = "macos")]
    if let Some(win) = app.get_webview_window("main") {
        let count = if total > 0 { Some(total) } else { None };
        let _ = win.set_badge_count(count);
    }
}

fn sync_now(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        for c in state.syncs.lock().await.values() {
            c.sync_now(true);
        }
    });
}
