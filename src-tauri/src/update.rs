//! App self-update: state-machine-driven check (startup, 24 h event-driven
//! window check, or manual), optional background download with byte progress,
//! minisign signature verification, clean WAL/sync shutdown, and user-initiated
//! install/restart.
//!
//! Artifacts come strictly from this project's GitHub Releases (`latest.json`,
//! minisign-signed); that endpoint is the only non-Google network contact the
//! app makes, added on the maintainer's explicit request (ADR 0027).

use crate::AppState;
use crate::commands::{CmdError, CmdResult};
use futures::FutureExt;
use serde::Serialize;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::UpdaterExt;

const REPO_RELEASES_BASE: &str = "https://github.com/abdallahsaber065/pulse-mail/releases/tag/v";
/// Minimum interval between automatic window-open update checks (24 hours).
const AUTO_RECHECK_MS: i64 = 24 * 60 * 60 * 1000;
/// Minimum interval before retrying a failed automatic check (1 hour).
const AUTO_ERROR_RETRY_MS: i64 = 60 * 60 * 1000;
/// Throttle interval for download progress events emitted to the UI.
const PROGRESS_THROTTLE: Duration = Duration::from_millis(120);

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum UpdatePhase {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Ready,
    Installing,
    Error,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateState {
    pub phase: UpdatePhase,
    pub current_version: String,
    pub version: Option<String>,
    pub date: Option<String>,
    pub notes: String,
    pub release_url: Option<String>,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub last_checked_at: Option<i64>,
    pub dismissed_version: Option<String>,
    pub error: Option<String>,
    /// True when this platform/packaging supports in-app replacement
    /// (Windows NSIS/MSI, macOS .app, Linux AppImage).
    pub can_auto_install: bool,
}

impl UpdateState {
    fn new(current_version: &str) -> Self {
        Self {
            phase: UpdatePhase::Idle,
            current_version: current_version.to_string(),
            version: None,
            date: None,
            notes: String::new(),
            release_url: None,
            downloaded_bytes: 0,
            total_bytes: None,
            last_checked_at: None,
            dismissed_version: None,
            error: None,
            can_auto_install: can_auto_install(),
        }
    }
}

/// Process-wide owner of update discovery, verified artifact bytes, and
/// serialized check/download/install operations.
pub struct UpdateManager {
    state: Mutex<UpdateState>,
    pending: tokio::sync::Mutex<Option<tauri_plugin_updater::Update>>,
    /// Minisign-verified binary bytes paired with their target version.
    /// Kept until `install()` succeeds so retrying a failed install is instant.
    downloaded: Mutex<Option<(String, Vec<u8>)>>,
    /// Serializes concurrent checks, downloads, and installs.
    op_lock: tokio::sync::Mutex<()>,
    /// Timestamp of the last automatic check attempt (ms since epoch).
    last_auto_attempt: Mutex<Option<i64>>,
}

impl UpdateManager {
    pub fn new(current_version: &str) -> Self {
        Self {
            state: Mutex::new(UpdateState::new(current_version)),
            pending: tokio::sync::Mutex::new(None),
            downloaded: Mutex::new(None),
            op_lock: tokio::sync::Mutex::new(()),
            last_auto_attempt: Mutex::new(None),
        }
    }

    pub fn snapshot(&self) -> UpdateState {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn update_and_emit(&self, app: &AppHandle, f: impl FnOnce(&mut UpdateState)) -> UpdateState {
        let snap = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            f(&mut guard);
            guard.clone()
        };
        let _ = app.emit("update-state", &snap);
        snap
    }
}

/// True when the running binary can replace itself via `tauri-plugin-updater`.
/// Linux `.deb`/`.rpm` installs are managed by the system package manager.
fn can_auto_install() -> bool {
    #[cfg(target_os = "linux")]
    {
        std::env::var_os("APPIMAGE").is_some()
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

/// Build the GitHub Releases page URL only for valid semver-like version tags.
pub(crate) fn release_url_for(version: &str) -> Option<String> {
    let clean = version.trim().trim_start_matches('v');
    if clean.is_empty() || clean.len() > 64 {
        return None;
    }
    if !clean
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))
    {
        return None;
    }
    if !clean.bytes().next().is_some_and(|b| b.is_ascii_digit()) || clean.contains("..") {
        return None;
    }
    Some(format!("{REPO_RELEASES_BASE}{clean}"))
}

/// Defense-in-depth host/scheme check on top of `tauri-plugin-updater`'s
/// Ed25519 minisign signature verification: only allow HTTPS downloads from
/// GitHub Releases hosts.
pub(crate) fn validate_download_url(url: &url::Url) -> bool {
    if url.scheme() != "https" {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let h = host.to_ascii_lowercase();
    h == "github.com" || h == "objects.githubusercontent.com" || h.ends_with(".githubusercontent.com")
}

/// Decide whether an automatic update check should run now.
/// - `window_recheck = false` (startup 45 s check): runs when never checked.
/// - `window_recheck = true` (user opened window): runs at most once per 24 h,
///   or after 1 h if a previous automatic attempt failed.
pub(crate) fn should_auto_check(
    last_checked_at: Option<i64>,
    last_attempt_at: Option<i64>,
    phase: UpdatePhase,
    now: i64,
    window_recheck: bool,
) -> bool {
    if matches!(
        phase,
        UpdatePhase::Checking | UpdatePhase::Downloading | UpdatePhase::Ready | UpdatePhase::Installing
    ) {
        return false;
    }
    if let Some(attempt) = last_attempt_at
        && now.saturating_sub(attempt) < AUTO_ERROR_RETRY_MS
    {
        return false;
    }
    if !window_recheck {
        return last_checked_at.is_none();
    }
    match last_checked_at {
        None => true,
        Some(ts) => now.saturating_sub(ts) >= AUTO_RECHECK_MS,
    }
}

/// Map low-level updater errors into short, friendly, non-technical sentences.
pub(crate) fn friendly_update_error(raw: &str, during_install: bool) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("signature") || lower.contains("minisign") || lower.contains("pubkey") {
        return "Update signature verification failed. Please download directly from GitHub Releases.".into();
    }
    if lower.contains("untrusted") || lower.contains("host") {
        return "Update download blocked because the release host could not be verified.".into();
    }
    if lower.contains("appimage") || lower.contains("not supported") || lower.contains("package") {
        return "Automatic install isn't supported for this package format. Download the latest release from GitHub."
            .into();
    }
    if lower.contains("dns")
        || lower.contains("connect")
        || lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("network")
        || lower.contains("offline")
        || lower.contains("hyper")
        || lower.contains("reqwest")
    {
        return "Couldn't reach GitHub Releases. Check your internet connection and try again.".into();
    }
    if lower.contains("404") || lower.contains("not found") || lower.contains("status code") {
        return "No published update manifest was found for this platform yet.".into();
    }
    if during_install {
        return "The update couldn't be installed. You can retry or download it from GitHub Releases.".into();
    }
    "Couldn't check for updates right now. Please try again later.".into()
}

async fn read_update_prefs(app: &AppHandle) -> Option<(bool, bool)> {
    let state = app.try_state::<AppState>()?;
    let read_store = state.read_store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let store = read_store.lock().unwrap_or_else(|e| e.into_inner());
        (
            crate::prefs::get(&store, "update_check") == "1",
            crate::prefs::get(&store, "update_auto_download") == "1",
        )
    })
    .await
    .ok()
}

/// Automatic check called once 45 s after startup (`window_recheck = false`)
/// and event-driven when the user opens the window (`window_recheck = true`,
/// gated to at most once every 24 hours). Never runs a polling loop.
pub async fn maybe_auto_check(app: AppHandle, window_recheck: bool) {
    let Some((enabled, auto_download)) = read_update_prefs(&app).await else {
        return;
    };
    if !enabled {
        return;
    }
    let Some(mgr) = app.try_state::<UpdateManager>() else {
        return;
    };
    let now = now_ms();
    {
        let snap = mgr.snapshot();
        let mut attempt = mgr.last_auto_attempt.lock().unwrap_or_else(|e| e.into_inner());
        if !should_auto_check(snap.last_checked_at, *attempt, snap.phase, now, window_recheck) {
            return;
        }
        *attempt = Some(now);
    }
    let app_clone = app.clone();
    let res = AssertUnwindSafe(run_check_internal(&app_clone, auto_download, false))
        .catch_unwind()
        .await;
    match res {
        Ok(Ok(snap)) => {
            if let Some(v) = snap.version {
                tracing::info!(version = %v, phase = ?snap.phase, "auto update check finished");
            } else {
                tracing::debug!("no update available");
            }
        }
        Ok(Err(e)) => tracing::debug!(error = %e, "auto update check failed"),
        Err(p) => tracing::error!(panic = %crate::sync::panic_text(&p), "auto update check panicked"),
    }
}

/// Run a check against GitHub Releases. When `auto_download` is true and a
/// newer version is found (not already downloaded), spawns the download task
/// immediately so manual checks don't block the UI waiting on binary bytes.
async fn run_check_internal(app: &AppHandle, auto_download: bool, manual: bool) -> Result<UpdateState, String> {
    let mgr = app.state::<UpdateManager>();
    let _op = mgr.op_lock.lock().await;

    // If an update is already downloaded & verified for the pending version,
    // keep it ready unless this is a manual re-check.
    if !manual && mgr.snapshot().phase == UpdatePhase::Ready {
        return Ok(mgr.snapshot());
    }

    mgr.update_and_emit(app, |s| {
        s.phase = UpdatePhase::Checking;
        s.error = None;
    });

    let updater = match app.updater_builder().build() {
        Ok(u) => u,
        Err(e) => {
            let msg = friendly_update_error(&e.to_string(), false);
            mgr.update_and_emit(app, |s| {
                s.phase = if manual { UpdatePhase::Error } else { UpdatePhase::Idle };
                s.error = if manual { Some(msg.clone()) } else { None };
            });
            return Err(e.to_string());
        }
    };

    let checked_at = now_ms();
    let found = match updater.check().await {
        Ok(u) => u,
        Err(e) => {
            let err_str = e.to_string();
            let msg = friendly_update_error(&err_str, false);
            mgr.update_and_emit(app, |s| {
                s.phase = if manual { UpdatePhase::Error } else { UpdatePhase::Idle };
                s.error = if manual { Some(msg) } else { None };
            });
            return Err(err_str);
        }
    };

    let Some(update) = found else {
        *mgr.pending.lock().await = None;
        *mgr.downloaded.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let snap = mgr.update_and_emit(app, |s| {
            s.phase = UpdatePhase::UpToDate;
            s.version = None;
            s.date = None;
            s.notes.clear();
            s.release_url = None;
            s.downloaded_bytes = 0;
            s.total_bytes = None;
            s.last_checked_at = Some(checked_at);
            s.error = None;
        });
        return Ok(snap);
    };

    if !validate_download_url(&update.download_url) {
        let msg = friendly_update_error("untrusted host", false);
        mgr.update_and_emit(app, |s| {
            s.phase = UpdatePhase::Error;
            s.last_checked_at = Some(checked_at);
            s.error = Some(msg);
        });
        return Err("untrusted update download URL".into());
    }

    let version = update.version.clone();
    let date = update.date.map(|d| d.to_string());
    let notes = update.body.clone().unwrap_or_default();
    let release_url = release_url_for(&version);

    let already_ready = mgr
        .downloaded
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|(v, _)| v == &version);

    if !already_ready {
        *mgr.downloaded.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    *mgr.pending.lock().await = Some(update);

    let should_download = auto_download && !already_ready && can_auto_install();
    let snap = mgr.update_and_emit(app, |s| {
        s.phase = if already_ready {
            UpdatePhase::Ready
        } else if should_download {
            UpdatePhase::Downloading
        } else {
            UpdatePhase::Available
        };
        s.version = Some(version.clone());
        s.date = date;
        s.notes = notes;
        s.release_url = release_url;
        if !already_ready {
            s.downloaded_bytes = 0;
            s.total_bytes = None;
        }
        s.last_checked_at = Some(checked_at);
        s.error = None;
    });

    drop(_op);

    if should_download {
        let app_bg = app.clone();
        tauri::async_runtime::spawn(async move {
            let res = AssertUnwindSafe(download_pending_internal(&app_bg))
                .catch_unwind()
                .await;
            match res {
                Ok(Ok(_)) => tracing::info!("background update download verified and ready"),
                Ok(Err(e)) => tracing::warn!(error = %e, "background update download failed"),
                Err(p) => tracing::error!(panic = %crate::sync::panic_text(&p), "update download panicked"),
            }
        });
    }

    Ok(snap)
}

/// Download and minisign-verify the pending update with throttled progress events.
async fn download_pending_internal(app: &AppHandle) -> Result<UpdateState, String> {
    let mgr = app.state::<UpdateManager>();
    let _op = mgr.op_lock.lock().await;

    let guard = mgr.pending.lock().await;
    let Some(update) = guard.as_ref() else {
        return Err("No update is available to download.".into());
    };
    let target_version = update.version.clone();

    if !validate_download_url(&update.download_url) {
        let msg = friendly_update_error("untrusted host", false);
        mgr.update_and_emit(app, |s| {
            s.phase = UpdatePhase::Error;
            s.error = Some(msg);
        });
        return Err("untrusted update download URL".into());
    }

    // Already downloaded and verified for this version?
    if mgr
        .downloaded
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|(v, _)| v == &target_version)
    {
        let snap = mgr.update_and_emit(app, |s| {
            s.phase = UpdatePhase::Ready;
            s.error = None;
        });
        return Ok(snap);
    }

    mgr.update_and_emit(app, |s| {
        s.phase = UpdatePhase::Downloading;
        s.downloaded_bytes = 0;
        s.total_bytes = None;
        s.error = None;
    });

    let app_progress = app.clone();
    let progress_state = Arc::new(Mutex::new((0u64, Instant::now() - PROGRESS_THROTTLE)));
    let progress_cb = progress_state.clone();

    let result = update
        .download(
            move |chunk_len, content_len| {
                let mut p = progress_cb.lock().unwrap_or_else(|e| e.into_inner());
                p.0 = p.0.saturating_add(chunk_len as u64);
                let downloaded = p.0;
                if p.1.elapsed() >= PROGRESS_THROTTLE {
                    p.1 = Instant::now();
                    drop(p);
                    if let Some(m) = app_progress.try_state::<UpdateManager>() {
                        m.update_and_emit(&app_progress, |s| {
                            s.phase = UpdatePhase::Downloading;
                            s.downloaded_bytes = downloaded;
                            s.total_bytes = content_len;
                        });
                    }
                }
            },
            || {},
        )
        .await;

    drop(guard);

    match result {
        Ok(bytes) => {
            let final_len = bytes.len() as u64;
            *mgr.downloaded.lock().unwrap_or_else(|e| e.into_inner()) = Some((target_version, bytes));
            let snap = mgr.update_and_emit(app, |s| {
                s.phase = UpdatePhase::Ready;
                s.downloaded_bytes = final_len;
                s.total_bytes = Some(final_len);
                s.error = None;
            });
            Ok(snap)
        }
        Err(e) => {
            let err_str = e.to_string();
            let msg = friendly_update_error(&err_str, false);
            mgr.update_and_emit(app, |s| {
                s.phase = UpdatePhase::Error;
                s.error = Some(msg);
            });
            Err(err_str)
        }
    }
}

/// Stop background sync workers and checkpoint SQLite WAL before replacing
/// the running executable so no local cache writes are interrupted.
async fn prepare_for_install(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    state.installing_update.store(true, Ordering::Release);
    let controllers: Vec<_> = {
        let mut syncs = state.syncs.lock().await;
        std::mem::take(&mut *syncs).into_values().collect()
    };
    for c in controllers {
        c.stop();
    }
    let store = state.store.clone();
    let _ = tauri::async_runtime::spawn_blocking(move || {
        let guard = store.lock().unwrap_or_else(|e| e.into_inner());
        let _ = guard.checkpoint_wal();
    })
    .await;
}

/// Current update state snapshot (used to hydrate reopened windows).
#[tauri::command]
pub fn update_status(app: AppHandle) -> CmdResult<UpdateState> {
    let Some(mgr) = app.try_state::<UpdateManager>() else {
        return Err(CmdError::new("The app isn't ready yet."));
    };
    Ok(mgr.snapshot())
}

/// Manual check from Settings, Tray, or Command Palette.
#[tauri::command]
pub async fn update_check(app: AppHandle) -> CmdResult<UpdateState> {
    let Some((_, auto_download)) = read_update_prefs(&app).await else {
        return Err(CmdError::new("The app isn't ready yet."));
    };
    match run_check_internal(&app, auto_download, true).await {
        Ok(snap) => Ok(snap),
        Err(e) => {
            tracing::debug!(error = %e, "manual update check failed");
            Err(CmdError::new(friendly_update_error(&e, false)))
        }
    }
}

/// Explicit download for a discovered update (when auto-download is off, or
/// when retrying after a download failure). Starts immediately and streams
/// progress via `"update-state"`.
#[tauri::command]
pub async fn update_download(app: AppHandle) -> CmdResult<UpdateState> {
    let Some(mgr) = app.try_state::<UpdateManager>() else {
        return Err(CmdError::new("The app isn't ready yet."));
    };
    if !can_auto_install() {
        return Err(CmdError::new(
            "Automatic install isn't supported for this package format. Download the latest release from GitHub.",
        ));
    }
    let snap = mgr.snapshot();
    if snap.phase == UpdatePhase::Ready {
        return Ok(snap);
    }
    if snap.phase == UpdatePhase::Downloading {
        return Ok(snap);
    }
    if mgr.pending.lock().await.is_none() {
        return Err(CmdError::new("Check for updates first."));
    }
    let next = mgr.update_and_emit(&app, |s| {
        s.phase = UpdatePhase::Downloading;
        s.downloaded_bytes = 0;
        s.total_bytes = None;
        s.error = None;
    });
    let app_bg = app.clone();
    tauri::async_runtime::spawn(async move {
        let res = AssertUnwindSafe(download_pending_internal(&app_bg))
            .catch_unwind()
            .await;
        match res {
            Ok(Ok(_)) => tracing::info!("manual update download verified and ready"),
            Ok(Err(e)) => tracing::warn!(error = %e, "manual update download failed"),
            Err(p) => tracing::error!(panic = %crate::sync::panic_text(&p), "manual update download panicked"),
        }
    });
    Ok(next)
}

/// Dismiss the TopBar update pill for a specific version (Settings still shows it).
#[tauri::command]
pub fn update_dismiss(app: AppHandle, version: String) -> CmdResult<UpdateState> {
    if release_url_for(&version).is_none() {
        return Err(CmdError::new("Unknown version."));
    }
    let Some(mgr) = app.try_state::<UpdateManager>() else {
        return Err(CmdError::new("The app isn't ready yet."));
    };
    let clean = version.trim().trim_start_matches('v').to_string();
    Ok(mgr.update_and_emit(&app, |s| {
        s.dismissed_version = Some(clean);
    }))
}

/// Install the verified update (downloading first if called directly from
/// `Available`), cleanly checkpointing SQLite and stopping sync workers before
/// launching the installer / restarting.
#[tauri::command]
pub async fn update_install(app: AppHandle) -> CmdResult<()> {
    if !can_auto_install() {
        return Err(CmdError::new(
            "Automatic install isn't supported for this package format. Download the latest release from GitHub.",
        ));
    }

    // Ensure bytes are downloaded and minisign-verified first.
    let needs_download = {
        let mgr = app.state::<UpdateManager>();
        let target = mgr.pending.lock().await.as_ref().map(|u| u.version.clone());
        let Some(ver) = target else {
            return Err(CmdError::new("No update is available yet."));
        };
        !mgr.downloaded
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|(v, _)| v == &ver)
    };
    if needs_download {
        download_pending_internal(&app)
            .await
            .map_err(|e| CmdError::new(friendly_update_error(&e, false)))?;
    }

    let mgr = app.state::<UpdateManager>();
    let _op = mgr.op_lock.lock().await;
    let guard = mgr.pending.lock().await;
    let Some(update) = guard.as_ref() else {
        return Err(CmdError::new("No update is available yet."));
    };
    let bytes = mgr
        .downloaded
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .filter(|(v, _)| v == &update.version)
        .map(|(_, b)| b.clone())
        .ok_or_else(|| CmdError::new("Update download wasn't found. Try downloading again."))?;

    mgr.update_and_emit(&app, |s| {
        s.phase = UpdatePhase::Installing;
        s.error = None;
    });

    prepare_for_install(&app).await;

    let outcome = update.install(&bytes).map_err(|e| e.to_string());
    if let Err(e) = outcome {
        tracing::warn!(error = %e, "update install failed");
        if let Some(state) = app.try_state::<AppState>() {
            state.installing_update.store(false, Ordering::Release);
        }
        // Resume background sync so the app remains fully functional.
        tauri::async_runtime::spawn(crate::commands::resume(app.clone()));
        let msg = friendly_update_error(&e, true);
        mgr.update_and_emit(&app, |s| {
            s.phase = UpdatePhase::Error;
            s.error = Some(msg.clone());
        });
        return Err(CmdError::new(msg));
    }

    // Windows: passive NSIS installer exits the app itself (`installing_update`
    // ensures `ExitRequested` will not block it). macOS/Linux: swap & restart.
    #[cfg(windows)]
    {
        Ok(())
    }
    #[cfg(not(windows))]
    {
        app.restart()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_url_validates_semver() {
        assert_eq!(
            release_url_for("0.5.0").as_deref(),
            Some("https://github.com/abdallahsaber065/pulse-mail/releases/tag/v0.5.0")
        );
        assert_eq!(
            release_url_for("v1.2.3-beta.1+42").as_deref(),
            Some("https://github.com/abdallahsaber065/pulse-mail/releases/tag/v1.2.3-beta.1+42")
        );
        assert!(release_url_for("").is_none());
        assert!(release_url_for("../etc/passwd").is_none());
        assert!(release_url_for("0.5.0/../../evil").is_none());
        assert!(release_url_for("0.5.0?x=1").is_none());
        assert!(release_url_for("not-a-version").is_none());
    }

    #[test]
    fn download_url_allows_only_https_github_hosts() {
        let ok1 = url::Url::parse(
            "https://github.com/abdallahsaber065/pulse-mail/releases/download/v0.5.0/Pulse.Mail_0.5.0_x64-setup.exe",
        )
        .unwrap();
        let ok2 = url::Url::parse("https://objects.githubusercontent.com/github-production-release-asset/123").unwrap();
        let ok3 = url::Url::parse("https://release-assets.githubusercontent.com/file.exe").unwrap();
        assert!(validate_download_url(&ok1));
        assert!(validate_download_url(&ok2));
        assert!(validate_download_url(&ok3));

        let http_bad = url::Url::parse("http://github.com/foo/bar.exe").unwrap();
        let evil_bad = url::Url::parse("https://evil.example.com/github.com/bar.exe").unwrap();
        let suffix_bad = url::Url::parse("https://fakegithubusercontent.com/bar.exe").unwrap();
        assert!(!validate_download_url(&http_bad));
        assert!(!validate_download_url(&evil_bad));
        assert!(!validate_download_url(&suffix_bad));
    }

    #[test]
    fn friendly_error_maps_signature_network_and_package_errors() {
        assert!(
            friendly_update_error("minisign signature mismatch", false)
                .to_lowercase()
                .contains("signature")
        );
        assert!(
            friendly_update_error("reqwest dns connect timeout", false)
                .to_lowercase()
                .contains("internet connection")
        );
        assert!(
            friendly_update_error("404 not found", false)
                .to_lowercase()
                .contains("manifest")
        );
        assert!(
            friendly_update_error("AppImage not supported", true)
                .to_lowercase()
                .contains("package format")
        );
        assert!(
            friendly_update_error("unknown io error", true)
                .to_lowercase()
                .contains("couldn't be installed")
        );
    }

    #[test]
    fn should_auto_check_respects_24h_cooldown_and_busy_phases() {
        let now = 10_000_000_000i64;
        // Startup check runs once when never checked.
        assert!(should_auto_check(None, None, UpdatePhase::Idle, now, false));
        // Startup check does not re-run once already checked.
        assert!(!should_auto_check(
            Some(now - 10_000),
            None,
            UpdatePhase::UpToDate,
            now,
            false
        ));
        // Window recheck waits 24 hours.
        assert!(!should_auto_check(
            Some(now - (AUTO_RECHECK_MS - 1000)),
            None,
            UpdatePhase::UpToDate,
            now,
            true
        ));
        assert!(should_auto_check(
            Some(now - AUTO_RECHECK_MS),
            None,
            UpdatePhase::UpToDate,
            now,
            true
        ));
        // Recent failed attempt respects 1-hour backoff.
        assert!(!should_auto_check(
            None,
            Some(now - 60_000),
            UpdatePhase::Idle,
            now,
            true
        ));
        assert!(should_auto_check(
            None,
            Some(now - AUTO_ERROR_RETRY_MS),
            UpdatePhase::Idle,
            now,
            true
        ));
        // Never interrupt active download / ready / installing phases.
        assert!(!should_auto_check(None, None, UpdatePhase::Downloading, now, true));
        assert!(!should_auto_check(None, None, UpdatePhase::Ready, now, true));
        assert!(!should_auto_check(None, None, UpdatePhase::Installing, now, true));
    }

    #[test]
    fn manager_initial_snapshot_uses_current_version() {
        let mgr = UpdateManager::new("0.4.4");
        let snap = mgr.snapshot();
        assert_eq!(snap.phase, UpdatePhase::Idle);
        assert_eq!(snap.current_version, "0.4.4");
        assert!(snap.version.is_none());
        assert_eq!(snap.downloaded_bytes, 0);
    }
}
