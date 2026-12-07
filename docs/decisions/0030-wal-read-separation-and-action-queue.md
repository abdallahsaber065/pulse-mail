# ADR 0030: WAL Read/Write Separation, Background Action Queue, and Smart OTP Actions

## Status

Accepted — 2026-12-07

## Context

Even with optimistic UI overrides and SQLite query pushdown (ADR 0029), interactive actions could still feel sluggish or stutter under real mailbox load for four structural reasons:

1. **Single SQLite connection & synchronous IPC**: Background sync (`history_download`, `PRAGMA optimize`, `VACUUM`) shared one `Mutex<Store>` with UI queries, and several commands (`get_status`, `get_thread`, `account_storage`, `otp_feedback`, `copy_text`, `set_pref`, `set_notifications`, `set_destroy_on_close`, `set_image_sender`) ran synchronously on the Tauri command thread.
2. **Network-blocking mutations**: `Engine::modify_thread` awaited Gmail REST calls (with up to 60 s HTTP timeout and 429 retries) before returning to the frontend. Bulk actions fired N separate IPC calls and locked checkboxes while waiting, and rapid sequences like Archive → Undo could race out of order on the network.
3. **Refetch storms on local actions**: Every local `modify_thread` emitted `"mail-updated"`, causing the frontend to refetch labels, counts, the thread list, *and* reload the open `Reader` even when only a local label/read bit changed.
4. **Manual OTP cleanup & navigation polish**: Copying a one-time verification code (from a row pill, reader banner, shortcut, or native Windows/Linux toast) left the verification email unread; revisiting or switching threads reset iframe height to `120px` and split-pane triage closed to a blank pane on archive/trash.

## Decision

1. **Dedicated WAL read-only connection (`AppState.read_store`) & async IPC**:
   - Open a second SQLite connection via `Store::open_read_only` (`SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_NO_MUTEX`, `PRAGMA query_only = ON`, `PRAGMA busy_timeout = 5000`, `PRAGMA cache_size = -4000`) alongside the writer `AppState.store` (`PRAGMA busy_timeout = 5000`).
   - Convert remaining synchronous DB/I/O Tauri commands to `async` + `spawn_blocking`, routing read-only commands (`get_status`, `list_labels`, `list_threads`, `category_counts`, `search`, `search_server` hydration, `get_thread`, `account_storage`, `render_message` DB read, `search_contacts`, `create_selection` view scan, `tray::update_badge`, `copy_secret` pref lookup) to `read_store`.
   - Record LRU `touch_thread` asynchronously off the critical path in `get_thread`.
2. **Per-account FIFO background mutation worker (`ActionQueue`) & batch IPC**:
   - Add an unbounded FIFO `tokio::sync::mpsc` channel (`actions_tx`) and a panic-isolated worker task (`Engine::run_actions`, ADR 0007) per account engine, aborted cleanly by `SyncController::stop`.
   - `Engine::modify_thread` and `Engine::modify_threads_batch` commit locally in SQLite immediately (single transaction for batches via `Store::modify_threads_labels_batch`), emit lightweight `"counts-updated"`, enqueue the remote Gmail work, and return immediately.
   - On remote failure, the worker rolls back the failed threads locally, emits `"mail-updated"`, and emits `"action-failed"` (`ActionFailure`) so the UI surfaces a friendly revert notice.
   - Add allowlisted `modify_threads_batch` IPC command (max 500 keys, grouped by account) used by `use-selection.ts` so bulk actions execute in one IPC call without locking UI checkboxes.
   - `"counts-updated"` refreshes labels, category counts, the thread list, and the tray badge without reloading the open `Reader`.
3. **Smart OTP actions (`otp_mark_read`, default `"1"`)**:
   - Add `otp_mark_read` pref (default `"1"`, configurable in Settings → Alerts → Verification codes).
   - Copying a verification code (in-app OTP pill, context menu, Reader banner, `Shift+C`, Command Palette, DemoToast, or native Windows/Linux toast "Copy code" button) or opening a Reader sign-in link automatically marks unread verification mail as read (with positive sender OTP feedback and an in-app snackbar **Undo** button).
4. **Smoother navigation**:
   - `EmailFrame`: 64-entry LRU `heightCache` (`${messageId}:${dark}`) + `150ms` opacity fade-in to avoid layout jumps.
   - `ThreadList`: 90 ms hover prefetching (warming `threadCache` + Rust `RenderCache`), bounded per-view scroll restoration (reset to top on search), and CSS `contain: layout style` on virtualized rows.
   - `App` / `Reader`: split-pane auto-advance to next/previous thread on Archive/Trash/Spam/Restore, 70 ms debounced split-pane `j`/`k` switching with immediate prefetch, and `Reader` scroll-to-top strictly on `threadId` change.

## Consequences

- Single and bulk mail actions complete locally in a few milliseconds and never stall behind slow networks or background sync writes; rapid Archive + Undo sequences execute strictly in FIFO order against Gmail.
- UI reads remain responsive during full-history backfills, FTS merges, and `VACUUM` maintenance.
- Verification emails clear themselves automatically the moment the user copies a code (including directly from Windows/Linux toasts), with a one-click Undo and a Settings toggle for users who prefer keeping them unread.
