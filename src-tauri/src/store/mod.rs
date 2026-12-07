//! Local SQLite cache. The UI reads only from here, so opening the window
//! never waits on the network.
//!
//! The store is synchronous (rusqlite); callers keep lock scopes short and
//! never hold the connection across an `.await`.

mod migrations;
pub mod query;
pub mod selection;

mod accounts;
mod labels;
mod maintenance;
mod messages;
#[cfg(test)]
mod tests;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub type Result<T> = std::result::Result<T, rusqlite::Error>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContactSuggestion {
    pub name: String,
    pub email: String,
    pub frequency: i64,
}

/// A fully parsed message ready to be cached.
#[derive(Debug, Clone, Default)]
pub struct NewMessage {
    pub id: String,
    pub thread_id: String,
    pub internal_date: i64,
    pub from_name: String,
    pub from_email: String,
    pub to_list: String,
    pub subject: String,
    pub snippet: String,
    pub body_text: String,
    pub body_html: Option<String>,
    pub label_ids: Vec<String>,
    pub has_attachments: bool,
    pub otp_code: Option<String>,
    /// OTP detector confidence (0-100) for `otp_code` / `otp_link`.
    pub otp_score: i32,
    /// One-click sign-in / verification link, when no code was found.
    pub otp_link: Option<String>,
    /// "Expires in N minutes" (not stored; used for the toast).
    pub otp_expires_min: Option<u32>,
    pub cc_list: String,
    pub reply_to: String,
    /// `<id@host>` of this message, for replies.
    pub rfc_message_id: String,
    /// Space-separated `<id>` list from the References header.
    pub rfc_references: String,
    /// Raw `List-Unsubscribe` header value (angle-bracket URL list), if any.
    pub list_unsubscribe: Option<String>,
    pub attachments: Vec<NewAttachment>,
    /// Gmail sizeEstimate / raw size in bytes (0 = unknown).
    pub size: i64,
}

#[derive(Debug, Clone, Default)]
pub struct NewAttachment {
    pub part: u32,
    pub filename: String,
    pub mime: String,
    pub size: i64,
    pub content_id: Option<String>,
    pub inline: bool,
    pub data: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentRow {
    pub part: u32,
    pub filename: String,
    pub mime: String,
    pub size: i64,
    pub inline: bool,
    /// A copy is saved on this PC.
    pub stored: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: i64,
    pub email: String,
    pub history_id: Option<String>,
    pub last_sync_at: Option<i64>,
    /// "30d" | "90d" | "1y" | "all": how much history to download.
    pub sync_window: String,
    /// "all" | "primary" (Primary tab + codes) | "otp" | "off"
    pub notify: String,
    /// "setup" (onboarding not finished) | "pending" | "running" | "paused" | "done"
    pub backfill_state: String,
    #[serde(skip)]
    pub backfill_page: Option<String>,
    pub backfill_done: i64,
    pub backfill_total: i64,
    /// Gmail profile `messagesTotal` at sign-in (for estimates).
    pub messages_total: i64,
    /// History download phase: "" | "count" | "index" | "bodies" | "files".
    pub backfill_phase: String,
    /// Last history-download error shown to the user (None = fine).
    pub backfill_error: Option<String>,
    /// Attachments kept offline: "none" | "limit" | "all".
    pub attach_mode: String,
    /// Per-file limit for "limit", in MB.
    pub attach_max_mb: i64,
    pub display_name: String,
    /// Locally cached Google profile photo (a raster data URL).
    pub avatar_data: Option<String>,
    /// Account color ("" = automatic).
    pub color: String,
    /// Plain-text signature appended to new messages and replies.
    pub signature: String,
    /// Show Gmail's inbox tabs (Primary, Promotions, ...).
    pub category_tabs: bool,
}

/// Per-account settings the UI can change.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountSettings {
    pub display_name: Option<String>,
    pub color: Option<String>,
    pub signature: Option<String>,
    pub attach_mode: Option<String>,
    pub attach_max_mb: Option<i64>,
    pub category_tabs: Option<bool>,
}

pub const ATTACH_MODES: &[&str] = &["none", "limit", "all"];
pub const BACKFILL_PHASES: &[&str] = &["", "count", "index", "bodies", "files"];

/// Estimated download sizes for an account's range (bytes).
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SizeEstimate {
    /// Messages with a known size.
    pub sized: i64,
    pub total_bytes: i64,
    /// Same, counting messages with attachments as text only.
    pub text_bytes: i64,
}

pub const SYNC_WINDOWS: &[&str] = &["30d", "90d", "1y", "all"];
pub const BACKFILL_STATES: &[&str] = &["setup", "pending", "running", "paused", "done"];

const ACCOUNT_COLS: &str = "id, email, history_id, last_sync_at, sync_window, notify, backfill_state, backfill_page, \
                            backfill_done, backfill_total, messages_total, backfill_phase, backfill_error, \
                            attach_mode, attach_max_mb, COALESCE(NULLIF(display_name, ''), profile_name), \
                            color, signature, category_tabs, NULLIF(avatar_data, '')";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabelRow {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub unread: i64,
    pub total: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadRow {
    /// Owning account (threads from several accounts mix in the unified inbox).
    pub account_id: i64,
    pub thread_id: String,
    pub last_message_id: String,
    pub subject: String,
    pub from_name: String,
    pub from_email: String,
    pub snippet: String,
    pub internal_date: i64,
    pub message_count: i64,
    pub unread: bool,
    pub starred: bool,
    pub otp_code: Option<String>,
    /// Gmail marked a message of the thread IMPORTANT.
    pub important: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageRow {
    pub id: String,
    pub thread_id: String,
    pub internal_date: i64,
    pub from_name: String,
    pub from_email: String,
    pub to_list: String,
    pub subject: String,
    pub snippet: String,
    pub body_text: String,
    pub body_html: Option<String>,
    pub label_ids: Vec<String>,
    pub unread: bool,
    pub starred: bool,
    pub has_attachments: bool,
    pub otp_code: Option<String>,
    pub otp_link: Option<String>,
    pub body_loaded: bool,
    pub cc_list: String,
    pub reply_to: String,
    pub rfc_message_id: String,
    pub rfc_references: String,
    /// Raw `List-Unsubscribe` header (angle-bracket URL list), if any.
    pub list_unsubscribe: Option<String>,
    /// Real attachments (inline `cid:` images are not listed).
    pub attachments: Vec<AttachmentRow>,
}

/// A cached message for the OTP re-scan.
pub struct OtpRescanRow {
    pub rowid: i64,
    pub account_id: i64,
    pub id: String,
    pub subject: String,
    pub from: String,
    /// Body text, or the snippet when the body isn't cached.
    pub text: String,
    pub html: Option<String>,
    pub body_loaded: bool,
    pub promotional: bool,
    pub current_code: Option<String>,
    pub current_link: Option<String>,
    pub current_score: i32,
}

/// A changed OTP result to write back in batch.
pub struct OtpRescanUpdate {
    pub account_id: i64,
    pub id: String,
    pub from: String,
    pub code: Option<String>,
    pub link: Option<String>,
    pub score: i32,
}

/// (from_email, body_html, body_text, body_loaded)
pub type CachedBody = (String, Option<String>, String, bool);

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    /// Open a dedicated read-only WAL connection for UI queries so reads
    /// never block behind background sync writes, FTS merges, or VACUUM.
    pub fn open_read_only(path: &Path) -> Result<Self> {
        use rusqlite::OpenFlags;
        let conn =
            Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        conn.execute_batch(
            "PRAGMA query_only = ON;
             PRAGMA busy_timeout = 5000;
             PRAGMA temp_store = MEMORY;
             PRAGMA cache_size = -4000;",
        )?;
        Ok(Self { conn })
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;
             PRAGMA foreign_keys = ON;
             PRAGMA temp_store = MEMORY;
             PRAGMA cache_size = -20000;", // ~20 MB page cache: FTS scans on big mailboxes stay warm (tray-only RAM target relaxed to 50 MB to fit)
        )?;
        let mut store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&mut self) -> Result<()> {
        let current: i64 = self.conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        for (i, sql) in migrations::MIGRATIONS.iter().enumerate() {
            let version = i as i64 + 1;
            if version <= current {
                continue;
            }
            let tx = self.conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", version)?;
            tx.commit()?;
        }
        Ok(())
    }

    pub fn schema_version(&self) -> Result<i64> {
        self.conn.query_row("PRAGMA user_version", [], |r| r.get(0))
    }
}

impl Store {
    // ---- settings -------------------------------------------------------

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        self.conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
            .optional()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
}

fn write_labels(tx: &rusqlite::Transaction<'_>, account_id: i64, message_id: &str, label_ids: &[String]) -> Result<()> {
    tx.execute(
        "DELETE FROM message_labels WHERE account_id = ?1 AND message_id = ?2",
        params![account_id, message_id],
    )?;
    let mut stmt = tx
        .prepare_cached("INSERT OR IGNORE INTO message_labels(account_id, label_id, message_id) VALUES (?1, ?2, ?3)")?;
    for l in label_ids {
        stmt.execute(params![account_id, l, message_id])?;
    }
    Ok(())
}

fn map_account(r: &rusqlite::Row<'_>) -> Result<Account> {
    Ok(Account {
        id: r.get(0)?,
        email: r.get(1)?,
        history_id: r.get(2)?,
        last_sync_at: r.get(3)?,
        sync_window: r.get(4)?,
        notify: r.get(5)?,
        backfill_state: r.get(6)?,
        backfill_page: r.get(7)?,
        backfill_done: r.get(8)?,
        backfill_total: r.get(9)?,
        messages_total: r.get(10)?,
        backfill_phase: r.get(11)?,
        backfill_error: r.get(12)?,
        attach_mode: r.get(13)?,
        attach_max_mb: r.get(14)?,
        display_name: r.get(15)?,
        color: r.get(16)?,
        signature: r.get(17)?,
        category_tabs: r.get(18)?,
        avatar_data: r.get(19)?,
    })
}

/// Gmail inbox tab of message `m`: Social / Promotions / Updates / Forums,
/// else Primary (Gmail files uncategorized mail under Primary too).
const CATEGORY_EXPR: &str = "COALESCE((SELECT c.label_id FROM message_labels c
     WHERE c.account_id = m.account_id AND c.message_id = m.id
       AND c.label_id IN ('CATEGORY_SOCIAL', 'CATEGORY_PROMOTIONS', 'CATEGORY_UPDATES', 'CATEGORY_FORUMS')
     LIMIT 1), 'CATEGORY_PERSONAL')";

pub const CATEGORIES: &[&str] = &[
    "CATEGORY_PERSONAL",
    "CATEGORY_PROMOTIONS",
    "CATEGORY_SOCIAL",
    "CATEGORY_UPDATES",
    "CATEGORY_FORUMS",
];

fn otp_bias(conn: &Connection, account_id: i64, sender: &str) -> Result<i32> {
    if sender.is_empty() {
        return Ok(0);
    }
    conn.query_row(
        "SELECT score FROM otp_feedback WHERE account_id = ?1 AND sender = lower(?2)",
        params![account_id, sender],
        |r| r.get(0),
    )
    .optional()
    .map(Option::unwrap_or_default)
}

/// The message's code/link unless "not a code" feedback for its sender pulls
/// the confidence under the threshold.
fn otp_after_feedback(conn: &Connection, account_id: i64, m: &NewMessage) -> Result<(Option<String>, Option<String>)> {
    if m.otp_code.is_none() && m.otp_link.is_none() {
        return Ok((None, None));
    }
    let bias = otp_bias(conn, account_id, &m.from_email)?;
    Ok(if m.otp_score + bias >= crate::otp::STORE_THRESHOLD {
        (m.otp_code.clone(), m.otp_link.clone())
    } else {
        (None, None)
    })
}

fn map_thread(r: &rusqlite::Row<'_>) -> Result<ThreadRow> {
    Ok(ThreadRow {
        thread_id: r.get(0)?,
        last_message_id: r.get(1)?,
        subject: r.get(2)?,
        from_name: r.get(3)?,
        from_email: r.get(4)?,
        snippet: r.get(5)?,
        internal_date: r.get(6)?,
        message_count: r.get(7)?,
        unread: r.get(8)?,
        starred: r.get(9)?,
        otp_code: r.get(10)?,
        account_id: r.get(11)?,
        important: r.get(12)?,
    })
}
