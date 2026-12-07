//! Reader commands: safe rendering, remote images, attachments, prefs.

use super::{CmdError, CmdResult, validate};
use crate::AppState;
use crate::prefs;
use crate::render::{self, RenderOptions, Rendered, Resources};
use base64::Engine as _;
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt as _;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderedMessage {
    #[serde(flatten)]
    rendered: Rendered,
    sender: String,
    /// The sender is on the "always show images" list.
    sender_allowed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct RenderKey {
    account_id: i64,
    message_id: String,
    dark: bool,
    original_colors: bool,
    include_remote: bool,
}

/// Bounded LRU cache of sanitized message frames (never holds > 24 entries or > 512 KB/entry).
#[derive(Default)]
pub struct RenderCache {
    order: std::collections::VecDeque<RenderKey>,
    entries: std::collections::HashMap<RenderKey, RenderedMessage>,
}

impl RenderCache {
    const MAX_ENTRIES: usize = 24;
    const MAX_DOC_BYTES: usize = 512 * 1024;

    fn get(&mut self, key: &RenderKey) -> Option<RenderedMessage> {
        let hit = self.entries.get(key).cloned()?;
        self.order.retain(|k| k != key);
        self.order.push_back(key.clone());
        Some(hit)
    }

    fn insert(&mut self, key: RenderKey, val: RenderedMessage) {
        if val.rendered.srcdoc.len() > Self::MAX_DOC_BYTES {
            return;
        }
        if self.entries.contains_key(&key) {
            self.order.retain(|k| k != &key);
        } else if self.order.len() >= Self::MAX_ENTRIES
            && let Some(old) = self.order.pop_front()
        {
            self.entries.remove(&old);
        }
        self.order.push_back(key.clone());
        self.entries.insert(key, val);
    }

    pub fn invalidate_message(&mut self, account_id: i64, message_id: &str) {
        self.order
            .retain(|k| !(k.account_id == account_id && k.message_id == message_id));
        self.entries
            .retain(|k, _| !(k.account_id == account_id && k.message_id == message_id));
    }

    pub fn invalidate_account(&mut self, account_id: i64) {
        self.order.retain(|k| k.account_id != account_id);
        self.entries.retain(|k, _| k.account_id != account_id);
    }

    pub fn clear(&mut self) {
        self.order.clear();
        self.entries.clear();
    }
}

fn account_id(state: &AppState, account_id: Option<i64>) -> CmdResult<i64> {
    Ok(super::resolve_account(state, account_id)?.id)
}

/// Sanitize and render one cached message for the reader's sandboxed frame.
/// Remote images are only fetched (through the Rust proxy) when the user
/// asked, the sender is allowlisted, or the "images" pref is "always".
#[tauri::command]
pub async fn render_message(
    state: State<'_, AppState>,
    message_id: String,
    dark: bool,
    show_images: bool,
    account_id: Option<i64>,
) -> CmdResult<RenderedMessage> {
    validate::gmail_id(&message_id)?;
    let account = self::account_id(&state, account_id)?;
    let read_store = state.read_store.clone();
    let mid = message_id.clone();
    let (from, html, text, body_loaded, inline, always, original, allowed) =
        tauri::async_runtime::spawn_blocking(move || -> CmdResult<_> {
            let store = read_store.lock().unwrap_or_else(|e| e.into_inner());
            let Some((from, html, text, body_loaded)) = store.message_body(account, &mid)? else {
                return Err(CmdError::new("That message isn't available."));
            };
            let inline = store.inline_images(account, &mid)?;
            let allowed = !from.is_empty() && store.images_allowed_from(account, &from)?;
            Ok((
                from,
                html,
                text,
                body_loaded,
                inline,
                prefs::get(&store, "images") == "always",
                prefs::get(&store, "email_dark") == "original",
                allowed,
            ))
        })
        .await
        .map_err(|_| CmdError::new("Couldn't display this message."))??;
    let include_remote = show_images || allowed || always;
    let cache_key = RenderKey {
        account_id: account,
        message_id: message_id.clone(),
        dark,
        original_colors: original,
        include_remote,
    };
    if body_loaded {
        let mut cache = state.render_cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cached) = cache.get(&cache_key) {
            return Ok(cached);
        }
    }
    let opts = RenderOptions {
        dark,
        original_colors: original,
    };
    let rendered = match html {
        Some(html) => {
            let mut res = Resources::default();
            for (cid, mime, data) in inline {
                let b64 = base64::engine::general_purpose::STANDARD.encode(&data);
                res.cids.insert(cid, format!("data:{mime};base64,{b64}"));
            }
            if include_remote {
                let scan = render::scan(&html);
                if !scan.remote.is_empty() {
                    res.images = state.images.fetch_all(&scan.remote).await;
                }
            }
            tauri::async_runtime::spawn_blocking(move || render::render_html(&html, res, opts))
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, "rendering a message failed");
                    CmdError::new("Couldn't display this message.")
                })?
        }
        None => render::render_text(&text, opts),
    };
    let out = RenderedMessage {
        rendered,
        sender: from,
        sender_allowed: allowed,
    };
    if body_loaded {
        state
            .render_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(cache_key, out.clone());
    }
    Ok(out)
}

/// Add/remove a sender from the "always show images" list.
#[tauri::command]
pub async fn set_image_sender(
    state: State<'_, AppState>,
    email: String,
    allowed: bool,
    account_id: Option<i64>,
) -> CmdResult<()> {
    validate::email(&email)?;
    let account = self::account_id(&state, account_id)?;
    let store = state.store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_images_allowed(account, &email, allowed)
    })
    .await
    .map_err(|_| CmdError::new("Couldn't save that setting."))??;
    state
        .render_cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .invalidate_account(account);
    Ok(())
}

/// Change a backend pref (see prefs.rs for keys and allowed values).
#[tauri::command]
pub async fn set_pref(state: State<'_, AppState>, key: String, value: String) -> CmdResult<()> {
    if !prefs::valid(&key, &value) {
        return Err(CmdError::new("Unknown setting."));
    }
    let invalidate = matches!(key.as_str(), "images" | "email_dark");
    let store = state.store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_setting(&key, &value)
    })
    .await
    .map_err(|_| CmdError::new("Couldn't save that setting."))??;
    if invalidate {
        state.render_cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedAttachment {
    path: String,
    opened: bool,
    /// Program-like file: saved but not opened (open it yourself if trusted).
    blocked: bool,
}

/// Extensions Windows will execute or that commonly carry malware.
const DANGEROUS: &[&str] = &[
    "exe",
    "com",
    "scr",
    "pif",
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "hta",
    "msi",
    "msp",
    "msc",
    "cpl",
    "dll",
    "jar",
    "lnk",
    "reg",
    "url",
    "scf",
    "inf",
    "appx",
    "msix",
    "appinstaller",
    "iso",
    "img",
    "vhd",
    "vhdx",
    "application",
    "gadget",
    "chm",
    "settingcontent-ms",
    "xll",
    "library-ms",
];

pub fn is_dangerous(name: &str) -> bool {
    name.rsplit_once('.')
        .map(|(_, ext)| DANGEROUS.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// Download one attachment (re-fetching the message from Gmail), then either
/// open it with the default app (`open = true`, from a private cache folder)
/// or save it to Downloads and show it in Explorer. Files get the Windows
/// "downloaded from the internet" mark, and program-like files are never
/// opened directly.
#[tauri::command]
pub async fn save_attachment(
    app: AppHandle,
    state: State<'_, AppState>,
    message_id: String,
    part: u32,
    open: bool,
    account_id: Option<i64>,
) -> CmdResult<SavedAttachment> {
    validate::gmail_id(&message_id)?;
    let account = self::account_id(&state, account_id)?;
    let meta = state
        .store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .attachments(account, &message_id, true)?
        .into_iter()
        .find(|a| a.part == part)
        .ok_or_else(|| CmdError::new("That attachment isn't available."))?;
    // Saved on this PC (attachment policy), otherwise fetched from Gmail.
    let local = if meta.stored {
        crate::files::read(&state.files_dir, account, &message_id, part)
    } else {
        None
    };
    let bytes = match local {
        Some(b) => b,
        None => {
            let engine = super::engine_for(&state, Some(account)).await?;
            let raw = engine.fetch_raw(&message_id).await?;
            tauri::async_runtime::spawn_blocking(move || {
                mail_parser::MessageParser::default()
                    .parse(&raw)
                    .and_then(|p| p.attachment(part).map(|a| a.contents().to_vec()))
            })
            .await
            .ok()
            .flatten()
            .ok_or_else(|| CmdError::new("Couldn't read that attachment."))?
        }
    };

    let name = crate::sync::mime::safe_filename(&meta.filename);
    let dir = if open {
        app.path().app_cache_dir()?.join("attachments").join(&message_id)
    } else {
        app.path().download_dir()?
    };
    std::fs::create_dir_all(&dir).map_err(io_err)?;
    let path = unique_path(&dir, &name);
    std::fs::write(&path, &bytes).map_err(io_err)?;
    mark_of_the_web(&path);
    tracing::info!(bytes = bytes.len(), open, "attachment saved");

    let blocked = is_dangerous(&name);
    let opened = if open && !blocked {
        app.opener().open_path(path.display().to_string(), None::<&str>)?;
        true
    } else {
        app.opener().reveal_item_in_dir(&path)?;
        false
    };
    Ok(SavedAttachment {
        path: path.display().to_string(),
        opened,
        blocked: open && blocked,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentData {
    pub filename: String,
    pub mime: String,
    pub size: usize,
    pub data_base64: String,
}

/// Read attachment contents (cached or fetched from Gmail) and return base64 for in-app preview.
#[tauri::command]
pub async fn get_attachment_data(
    state: State<'_, AppState>,
    message_id: String,
    part: u32,
    account_id: Option<i64>,
) -> CmdResult<AttachmentData> {
    validate::gmail_id(&message_id)?;
    let account = self::account_id(&state, account_id)?;
    let meta = state
        .store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .attachments(account, &message_id, true)?
        .into_iter()
        .find(|a| a.part == part)
        .ok_or_else(|| CmdError::new("That attachment isn't available."))?;

    let local = if meta.stored {
        crate::files::read(&state.files_dir, account, &message_id, part)
    } else {
        None
    };
    let bytes = match local {
        Some(b) => b,
        None => {
            let engine = super::engine_for(&state, Some(account)).await?;
            let raw = engine.fetch_raw(&message_id).await?;
            tauri::async_runtime::spawn_blocking(move || {
                mail_parser::MessageParser::default()
                    .parse(&raw)
                    .and_then(|p| p.attachment(part).map(|a| a.contents().to_vec()))
            })
            .await
            .ok()
            .flatten()
            .ok_or_else(|| CmdError::new("Couldn't read that attachment."))?
        }
    };

    let data_base64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(AttachmentData {
        filename: meta.filename,
        mime: meta.mime,
        size: bytes.len(),
        data_base64,
    })
}

fn io_err(e: std::io::Error) -> CmdError {
    tracing::warn!(error = %e, "attachment write failed");
    CmdError::new("Couldn't save the file.")
}

/// `name.ext`, `name (1).ext`, ... — never overwrite an existing file.
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    (1..1000)
        .map(|i| dir.join(format!("{stem} ({i}){ext}")))
        .find(|p| !p.exists())
        .unwrap_or_else(|| dir.join(format!("{stem}-{}{ext}", crate::sync::now_ms())))
}

/// Zone.Identifier stream: Windows (SmartScreen, Office Protected View)
/// treats the file as downloaded from the internet.
fn mark_of_the_web(path: &Path) {
    #[cfg(windows)]
    {
        let ads = format!("{}:Zone.Identifier", path.display());
        if let Err(e) = std::fs::write(ads, "[ZoneTransfer]\r\nZoneId=3\r\n") {
            tracing::debug!(error = %e, "could not write mark of the web");
        }
    }
    #[cfg(not(windows))]
    let _ = path;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dangerous_extensions() {
        assert!(is_dangerous("invoice.PDF.exe"));
        assert!(is_dangerous("x.js") && is_dangerous("a.lnk") && is_dangerous("b.iso"));
        assert!(!is_dangerous("report.pdf") && !is_dangerous("photo.jpg") && !is_dangerous("noext"));
    }

    #[test]
    fn unique_paths_never_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let a = unique_path(dir.path(), "r.pdf");
        std::fs::write(&a, b"1").unwrap();
        let b = unique_path(dir.path(), "r.pdf");
        assert_eq!(b.file_name().unwrap(), "r (1).pdf");
    }

    #[test]
    fn render_cache_evicts_and_invalidates() {
        let mut cache = RenderCache::default();
        let make_val = |len: usize| RenderedMessage {
            rendered: Rendered {
                srcdoc: "x".repeat(len),
                ..Default::default()
            },
            sender: "a@example.com".into(),
            sender_allowed: false,
        };
        // Oversized docs are not cached.
        let big_key = RenderKey {
            account_id: 1,
            message_id: "big".into(),
            dark: false,
            original_colors: false,
            include_remote: false,
        };
        cache.insert(big_key.clone(), make_val(RenderCache::MAX_DOC_BYTES + 1));
        assert!(cache.get(&big_key).is_none());

        // Fill up to MAX_ENTRIES and check LRU eviction.
        for i in 0..RenderCache::MAX_ENTRIES {
            let k = RenderKey {
                account_id: 1,
                message_id: format!("m{i}"),
                dark: false,
                original_colors: false,
                include_remote: false,
            };
            cache.insert(k, make_val(16));
        }
        // Touch m0 so m1 becomes LRU.
        let k0 = RenderKey {
            account_id: 1,
            message_id: "m0".into(),
            dark: false,
            original_colors: false,
            include_remote: false,
        };
        assert!(cache.get(&k0).is_some());
        let k_extra = RenderKey {
            account_id: 2,
            message_id: "m_extra".into(),
            dark: false,
            original_colors: false,
            include_remote: false,
        };
        cache.insert(k_extra.clone(), make_val(16));
        let k1 = RenderKey {
            account_id: 1,
            message_id: "m1".into(),
            dark: false,
            original_colors: false,
            include_remote: false,
        };
        assert!(cache.get(&k1).is_none(), "m1 should be evicted as LRU");
        assert!(cache.get(&k0).is_some(), "m0 was recently read");

        cache.invalidate_message(1, "m0");
        assert!(cache.get(&k0).is_none());
        assert!(cache.get(&k_extra).is_some());
        cache.invalidate_account(2);
        assert!(cache.get(&k_extra).is_none());
    }
}
