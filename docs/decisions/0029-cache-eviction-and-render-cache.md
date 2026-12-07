# ADR 0029: LRU Body Eviction, Render Cache, and Idle Memory Trim

## Status

Accepted — 2026-12-06

## Context

As local mailboxes grow past the initial onboarding sync, three bottlenecks emerge:

1. **Thread-list & search SQLite queries**: `list_threads_in` and `search_page` read wide columns (or grouped over full rows before limiting), and `get_thread` ran N+1 attachment queries per message.
2. **Repeated HTML sanitization & IPC re-rendering**: Switching back and forth between threads or toggling dark mode re-sanitized the same message HTML in Rust on every `render_message` call.
3. **Unbounded cache & idle tray memory**: Reaching `storage_budget_mb` stopped body downloads cleanly, but never reclaimed space from old, read, non-starred messages (`body_html` + `body_text` + inline attachments), and hiding to the tray kept SQLite's page cache and rendered strings warm indefinitely.

## Decision

1. **Database pushdown & indexes (Migration 12)**:
   - Add `last_opened_at` on `messages`, plus partial/covering indexes `messages_from_email`, `messages_evict`, and `message_labels_label_acct`.
   - Rewrite `list_threads_in` to group narrow `(account_id, thread_id, last_date, cnt, any_unread, any_starred)` keys in a `WITH hits` CTE with `LIMIT`/`OFFSET` before hydrating the winning rows; rewrite `search_page` to project narrow keys and batch attachments in `get_thread`.
2. **LRU body eviction & manual maintenance**:
   - Record `last_opened_at` when threads open (`touch_thread`).
   - Add `Store::evict_bodies_to_budget(budget_bytes, min_keep_after_ms)` which evicts `body_html` and inline attachments (keeping metadata, `snippet`, and FTS5 searchable headers) in least-recently-opened order for read, non-starred messages older than 30 days until total storage fits below 90% of `storage_budget_mb`, then runs `VACUUM` and `PRAGMA optimize`.
   - Trigger eviction once per sync pass when `history_download` hits budget, and expose **Free up space** (`evict_cache`), **Compact cache** (`compact_cache`), and **Rebuild search index** (`rebuild_search_index`) in Settings → Storage.
3. **Render cache & idle tray trim**:
   - Add an in-memory 24-entry LRU `RenderCache` (skipping entries > 512 KB, invalidated on `store_raw`, `set_image_sender`, and `set_pref`).
   - Schedule `schedule_idle_trim` 120 seconds after hiding/minimizing the window to clear `RenderCache` and run `PRAGMA shrink_memory`.
   - Wire `imap_reconnect: Arc<Notify>` into `imap_idle` so sleep/wake and offline→online transitions wake the IMAP backoff immediately.

## Consequences

- Metadata rows and full-text search remain intact even after old bodies are evicted; re-opening an evicted thread seamlessly re-downloads its body on demand.
- Thread reopening is instantaneous from `RenderCache`, while tray-only RAM usage shrinks after 2 minutes in the background.
