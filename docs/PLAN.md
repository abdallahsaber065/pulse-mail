# Pulse Mail: plan and progress

Phases with acceptance criteria, performance targets and the progress log.
What each item means in detail: [ROADMAP.md](ROADMAP.md). What works
today: [STATUS.md](STATUS.md). How we work: [WORKFLOW.md](WORKFLOW.md).

## Goal

Never open Gmail on the web again. A Windows tray app that is always on,
tells you about new mail within seconds (from every account), makes
verification codes one click away, and opens any email instantly. Looks like
Gmail, only cleaner. Fast and light: about 200 MB at most with the window open.

## Performance targets

Measured on the user's PC (release build unless noted, one Gmail account).
"p50/p95" are over at least 20 samples. The log markers exist
(`toast shown`, `startup ready`, `window shown`) and
`scripts/measure.ps1` samples app + WebView2 RAM; run the session once and
fill the Measured column ([VERIFY-LIVE.md](VERIFY-LIVE.md) §6).

| Metric | Target | How to measure | Measured |
| --- | --- | --- | --- |
| First 50 inbox rows on a fresh sign-in | ≤ 1.5 s | `cargo run --example sync_bench` (in `src-tauri`), or the activity line "Inbox ready: N newest messages in X s" | ≈1.0 s bench; 2.4 s in debug app ✅ |
| New-mail toast latency (Gmail receives it, toast shows) | p50 ≤ 3 s, p95 ≤ 6 s | Send a test mail with a timestamp in the subject; compare with the log line `toast shown` | not yet (log line exists) |
| Latency with IMAP down (fallback polling) | ≤ 65 s | Block imap.gmail.com in the firewall, repeat | not yet |
| Idle RAM, tray only (window destroyed) | ≤ 50 MB private working set for `pulse-mail.exe` (raised from 25 MB: the 20 MB SQLite page cache that keeps search fast on big mailboxes is worth more than the last 20 MB of idle RAM) | `scripts\measure.ps1` (app private column) after 10 min idle | not yet |
| Idle RAM, window hidden (hide-on-close) | ≤ 120 MB total incl. WebView2 processes | `scripts\measure.ps1` (total column) | not yet |
| RAM, window open, reading mail | ≤ 200 MB total | same, while reading a large HTML mail | not yet |
| Idle CPU | ≈ 0 % (no wakeups beyond IDLE refresh every 20 min and the 15 min safety poll) | Process Explorer → CPU / context switches | not yet |
| Reopen window from tray, hidden mode | ≤ 100 ms to first paint | `window shown` log line (ms since start) + visual paint | not yet (log line exists) |
| Reopen window from tray, destroy mode | ≤ 600 ms to first paint | `window shown` log line, `fresh=true` | not yet (log line exists) |
| Toast "Copy code" → clipboard | ≤ 200 ms | manual | not yet |
| Thread list scroll | 60 fps with 10k rows | DevTools performance panel | not yet |
| Search in local cache | ≤ 50 ms for 10k messages | timing around the `search` command | not yet |
| Cold start at login to tray | ≤ 1.5 s, no window | log timestamps | not yet |
| Installer size | ≤ 10 MB | NSIS output | not yet |

## Phases

Each phase ends with every box checked, the gates in WORKFLOW.md green,
STATUS.md and this file updated, and the acceptance test done on the
user's PC. IDs (H1, A1, …) refer to [ROADMAP.md](ROADMAP.md).

### Phase 0: foundations ✅ (2026-10-21)

- [x] Project scaffold: Tauri v2 + SolidJS + TS + Tailwind v4, pnpm
- [x] Docs: README, AGENTS.md (+ CLAUDE.md pointer), PLAN, ARCHITECTURE, DESIGN, SECURITY, SETUP-GOOGLE-OAUTH, ADRs
- [x] `.gitignore` keeps secrets, databases and builds out of git

### Phase 1: notifications that never miss (nearly done)

Goal: useful on day one even before the inbox UI is polished.

- [x] OAuth 2.0 installed-app flow: PKCE S256, loopback `127.0.0.1:<random>`, state check, 5 min timeout
- [x] Client config read from a local file outside the repo (`%APPDATA%\com.abdallah.pulsemail\google-oauth-client.json`)
- [x] Refresh token in Windows Credential Manager (`keyring`), access token in memory only, `Secret` type that can't be logged
- [x] SQLite cache with migrations, FTS5 search, label table, settings table
- [x] OTP extractor (English + Arabic, Arabic-Indic digits, spaced and hyphenated codes, rejects promos, amounts, years, URLs) with unit tests
- [x] Gmail REST client: profile, labels, messages.list, messages.get (raw), history.list with paging; history folding into a delta (unit tested)
- [x] Sync engine: history delta, 404 → full resync, 401 → token refresh and retry, empty-wake retry
- [x] Fast first sync (2026-10-21): 50 newest INBOX messages as metadata in one Gmail batch request, rows stream to the UI; bodies prefetched for the top 12 and loaded lazily on open; older mail (90 days, up to 500) backfilled in the background at ≤ 250 quota units/s
- [x] Sync resilience: each pass runs under `catch_unwind`, status always resets, panics are logged and retried; 429 / 403 rate-limit → backoff and retry
- [x] IMAP IDLE doorbell over XOAUTH2 + rustls; re-IDLE every 20 min; reconnect with exponential backoff (1 s → 60 s); polling fallback 60 s when IMAP is down
- [x] Windows toasts via WinRT with "Copy code" and "Open" buttons; click opens that thread
- [x] Tray icon + menu (Open, Check mail now, Quit); single instance; start at login with `--minimized`
- [x] Window lifecycle: hide on close by default; destroy on close as a setting; app keeps running with no window
- [x] First-pass Gmail-like UI: top bar with search, sidebar with labels and unread counts, virtualized thread list with OTP chips, reader pane with sandboxed HTML, image blocking, OTP banner, light/dark, shortcuts, setup and sign-in screens, browser mock mode
- [x] **User:** create Google OAuth client and save the JSON (see `SETUP-GOOGLE-OAUTH.md`)
- [x] First real sign-in and full sync on the user's PC
- [x] Add `toast shown` / `startup ready` / `window shown` log lines and
      `scripts/measure.ps1` (done 2026-10-24; the measurement session itself
      is [VERIFY-LIVE.md](VERIFY-LIVE.md) §6, needs the user's account)
- [ ] Measure toast latency (p50/p95), idle RAM in both close modes, cold
      start, and reopen latency; then fix whatever is slow and decide ADR 0004
      ([M1](ROADMAP.md#m1))
- [ ] Verify toasts and "Copy code" with an installed (NSIS) build: dev builds show the PowerShell name/icon
- [ ] Measure idle RAM in both close modes; pick the default (ADR 0004)
- [x] Settings UI for: start with Windows, close behavior (plus theme, density, notifications all / codes only / off)
- [x] Transparency: top progress bar, status chip (Syncing n/m, Live, Up to date, offline, error + Retry), activity popover
- [x] No native `alert`/`confirm`/`prompt`: M3 dialog with scrim + animation, snackbar queue with Undo

Acceptance: a code sent to Gmail shows on a toast within the latency target,
"Copy code" puts it on the clipboard without opening a window, clicking the
toast opens that message, and it all still works after a sleep/resume and a
Wi-Fi drop.

### Phase 2: daily driver (read, find, triage, reply)

- [ ] List paging + reader body-error state (R3)
- [ ] Reading pane modes: right / bottom / no split / new window (R1)
- [ ] Search with Gmail operators, server search merged with local (S1), "load older" (H2)
- [ ] Trash, spam, archive everywhere, mute (T1); label picker (T2)
- [ ] Attachments: list, preview, save, inline `cid:` images (C4)
- [ ] Reply, reply all, forward, compose with drafts sync (C1); undo send (C2)
- [ ] Remote images per sender (V1)
- [x] Mark read on open, star, archive, mark unread with optimistic UI and Undo (done 2026-10-21)

Acceptance: a full working day of mail triage and replies without opening Gmail web.

### Phase 3: every account, all history

- [ ] Account registry; N accounts syncing and notifying at once (A1, ADR 0012)
- [ ] Account rail, Ctrl+1…9, unified inbox (A1, A2), per-account colors (A3)
- [ ] Per-account notification rules (N1)
- [ ] Resumable full-history backfill with progress and storage budget (H1, ADR 0014); DB maintenance (H3)

Acceptance: two accounts signed in; mail to the non-selected one toasts
within the latency target; switching accounts shows mail instantly; a full
mailbox backfill survives a restart and a sleep/resume.

### Phase 4: Windows citizen and polish

- [ ] App icon, AUMID registration, installed NSIS build tested, Action Center activation (W1)
- [ ] Tray unread badge (N3), quiet hours / Focus (N2), global hotkey (W3)
- [ ] OTP extras: auto-copy, clipboard clear, hide on lock screen, sender trust (O1)
- [ ] Command palette (K1); crash logs (V4); sleep/resume + network-change reconnect (X2)
- [ ] Settings page grown per U3

Acceptance: installed build used for a week with no dev console; every
target in the table above measured and met.

### Phase 5: lighter and faster

- [ ] Decide ADR 0004 from measurements; WebView2 `MemoryUsageTargetLevel = Low` when hidden
- [ ] Startup and idle profiling, release size check
- [ ] Optional: Gmail `users.watch` + Pub/Sub pull as a second push source (ADR 0002)
- [ ] Offline outbox (X1)

Acceptance: every performance target met and written down here.

### Later

Snooze (T3), send later (C2), categories (T4), unsubscribe helper (T7),
contacts autocomplete (C3), encryption at rest (V2), app lock (V3), auto-update
and signing (W2), `mailto:` handler (W4), i18n/RTL UI (U2), themes (U1), print
and export (R4), drag and drop (R5), mini window (R6), CI (M3).

## Progress log

- **2026-12-07 (in-app update handler, ADR 0027 amendment):** Upgraded the
  self-updater (`src-tauri/src/update.rs`) into a serialized, panic-isolated
  `UpdateManager` state machine (`update_status`, `update_check`,
  `update_download`, `update_install`, `update_dismiss`) emitting `"update-state"`
  with throttled byte progress. Fixed the silent manual check bug when
  `update_auto_download=1`, added HTTPS GitHub host validation + semver release
  URL checks, retained minisign-verified bytes across install retries, added
  event-driven 24 h re-checks on window open (zero background polling), and
  stopped sync engines + checkpointed SQLite WAL with `installing_update` exit
  gating before launching installers. Added persistent `TopBar` update chip,
  accessible `UpdateDialog` (safe plain-text release notes, progress bar,
  Restart & install), dedicated Settings → System → Updates card, dynamic tray
  menu item, Command Palette entries, interactive demo updater (`mock.ts`), and
  `CHANGELOG.md` release-notes extraction + signing-key check in `release.yml`.

- **2026-12-07 (responsiveness, WAL read separation, action queue & smooth navigation, ADR 0030):**
  Separated UI SQLite reads onto a dedicated WAL read-only connection
  (`AppState.read_store`, `PRAGMA query_only = ON`, `busy_timeout = 5000`) and
  converted remaining sync DB/I/O IPC commands (`get_status`, `get_thread`,
  `account_storage`, `otp_feedback`, `copy_text`, `set_destroy_on_close`,
  `set_notifications`, `set_image_sender`, `set_pref`) to `async` +
  `spawn_blocking`, firing `touch_thread` off the critical path in `get_thread`.
  Added a per-account FIFO background mutation worker (`Engine::run_actions`,
  panic-isolated) and allowlisted `modify_threads_batch` so single and bulk
  actions commit locally in SQLite immediately, emit lightweight
  `"counts-updated"` (refreshing counts/list/tray without reloading the open
  `Reader`), and flush to Gmail asynchronously with rollback + `"action-failed"`
  on failure. Added `otp_mark_read` pref (default `"1"`, Settings → Alerts →
  Verification codes) so copying a verification code (row pill, context menu,
  Reader banner, `Shift+C`, Command Palette, demo toast, and native Windows/Linux
  toast "Copy code" button) or opening a sign-in link marks unread verification
  mail as read with positive OTP feedback and a snackbar Undo. Smoothed
  navigation with `EmailFrame` 64-entry LRU height caching + fade-in, 90 ms
  hover & cursor thread/`RenderCache` prefetching, per-view scroll restoration,
  `contain: layout style` rows, split-pane auto-advance on Archive/Trash/Spam,
  and 70 ms debounced split-pane `j`/`k` switching. Gates: 150 Rust tests,
  `clippy -D warnings`, `cargo fmt --check`, 61 UI vitest, `tsc --noEmit`,
  `vite build`, `pnpm audit`, and live demo browser verification.

- **2026-11-01 (sign-in longevity):** Logs showed the refresh token, not the
  access token, being rejected (`invalid_grant`) 2.3 days after a fresh
  consent, while the second account's token on the same client survived 12+
  days — so not the 7-day Testing clock. The app now keeps a rotated refresh
  token (Google may return a new one on any refresh; it used to be dropped,
  which makes the next refresh fail), re-reads the credential store and
  retries once on `invalid_grant` (a reconnect from another window or a dev
  build no longer needs a restart), logs Google's error detail at debug level,
  and warns at sign-in when the response carries `refresh_token_expires_in`
  (Testing consent screen or time-based access).

- **2026-11-01 (credential ownership, ADR 0028):** One `TokenManager` per
  account in `AppState.tokens`, shared by that account's sync engine, IMAP
  IDLE task and commands: the credential store stays the source of truth, a
  reconnect adopts the new token in the same manager instead of adding a
  second writer, a rotated token is saved back, and sign-out closes the
  manager before deleting the entry so an in-flight refresh can neither serve
  nor rewrite it. New tests: `closed_manager_never_serves_a_token`,
  `closed_manager_refuses_a_new_credential`. Gates: 144 Rust tests,
  `clippy -D warnings`, `cargo fmt --check`.

- **2026-10-29 (custom domain):** Pages site canonical host is
  https://pulsemail.abdallahsaber.eu.cc/ (`site/CNAME`, 404 paths at `/`,
  Search Console / Branding notes in
  [GOOGLE-VERIFICATION.md](GOOGLE-VERIFICATION.md)). Old
  `*.github.io/pulse-mail/` URL 301s there.

- **2026-10-27 (v0.4.1):** Version bump across package.json, tauri.conf.json,
  Cargo.toml / Cargo.lock. CHANGELOG + GitHub release notes drafted in
  `docs/release-notes/v0.4.1.md`. Tag after merge — do not tag from the PR.

- **2026-10-27 (landing design pass):** Site restyled from app tokens
  (self-hosted Inter, 8px spacing, window chrome around shots, radio
  gallery). Demo mode gained URL flags for compose/settings/search/label/
  theme so screenshots are full-window fictional mail. Privacy/terms match
  the home chrome. OG image regenerated. README stills refreshed.

- **2026-10-27 (GitHub Pages landing):** Static site in `site/` (home,
  privacy, terms) deployed by `.github/workflows/pages.yml`
  (`actions/deploy-pages`). Target
  https://pulsemail.abdallahsaber.eu.cc/. Privacy policy matches
  `SCOPE` in `auth/oauth.rs`. Owner checklist:
  [GOOGLE-VERIFICATION.md](GOOGLE-VERIFICATION.md). Pages source must be
  set to GitHub Actions before the first deploy succeeds.

- **2026-10-27 (release OAuth embed):** `release.yml` passes
  `PULSE_GOOGLE_CLIENT_ID` / `PULSE_GOOGLE_CLIENT_SECRET` into the Tauri
  build (`option_env!`). Official-repo releases fail if they're missing;
  forks warn and still build. Local JSON still overrides. Docs:
  [RELEASING.md](RELEASING.md), [SETUP-GOOGLE-OAUTH.md](SETUP-GOOGLE-OAUTH.md).

- **2026-10-27 (launch docs + demo mailbox):** README overhauled for the
  public launch (v0.4.0 badge, download links, privacy/OAuth cap, demo GIF).
  Browser mock (`pnpm dev`) now seeds fictional mail only — no real brands
  or people — with Clients/Receipts labels and a Northwind OTP thread.
  `?toast=1` shows a demo-only OTP notification card; `PULSE_MAIL_DEMO=1`
  gates the same mock in a Tauri *dev* window. Release builds stay on the
  real IPC path. See [DEMO.md](DEMO.md).



- **2026-10-24 (v0.3.0 release prep):** Version bumped to 0.3.0 across
  package.json / tauri.conf.json / Cargo.toml; CHANGELOG.md added (Keep a
  Changelog format) covering everything since v0.2.1; README refreshed —
  honest release table (Windows installer ships; macOS/Linux build from
  source), v0.3.0 + 139-test badges, CHANGELOG in the docs index. Project
  positioning updated for the open-source direction (AGENTS.md "What this
  is"; MIT + contributing + sponsor were already in place). Final gates:
  139 Rust tests, 47 vitest, tsc, fmt. Release steps for the author: push
  the branch, merge the PR to main, tag `v0.3.0` on main — the release
  pipeline builds the Windows NSIS installer into a draft release.

- **2026-10-24 (perf, `8d0bd8c`):** Faster view switches: first page 50
  rows (was 200; older rows still append on scroll) and the last 8 view
  results cached per view (stale-while-revalidate) so revisiting a
  category/label/account renders instantly while a background refresh
  updates unread flags; optimistic overrides apply on top of cached rows.
  Bulk select-all sweep and the infinite-scroll trigger made page-size
  independent (selection-total based). tsc + 47 vitest; browser mock
  verified instant revisit.

- **2026-10-24 (dark-mode fix, `0ea8ffc`):** Smart dark: the html canvas
  is painted by Chromium outside the invert filter, so it showed the
  pre-inverted LIGHT background with inverted (light) text — washed out.
  Canvas now gets the final dark color; body carries the pre-inverted
  light one. Original colors: the iframe element's `color-scheme: dark`
  fought the light document; removed, and white is forced on html+body so
  white mail renders as a white card. Test pins all four mode
  combinations. 139 Rust tests, tsc.

- **2026-10-24 (toast-open marks read, `93ba60a`):** User reported that
  opening a mail from a notification never changed its read status. The
  row-click path marked read, but the toast path (`openTarget`) and the
  `?thread=` deep link didn't — both now share `markOpenedRead` (optimistic
  when the row is visible, idempotent modify + refresh otherwise). Removing
  the dead deep-link effect also fixed a latent bug: closing a deep-linked
  thread re-opened it, because the effect re-ran when selected became null.
  Verified in the browser mock (bold cleared, Back closes).

- **2026-10-24 (unsubscribe helper, T7 link variant):** `List-Unsubscribe`
  added to the metadata batch query and parsed on both fetch paths
  (mail-parser types the header as an address list — `<https://…>` looks
  like an angle-addr — so the angle-bracket URL list is rebuilt; CR/LF
  sanitized). Migration 11 stores it; metadata refreshes never clear a
  stored value. The reader shows an Unsubscribe button on messages that
  have one; the web link opens in the system browser and mailto opens a
  pre-filled compose, both via the existing phishing-checked link path.
  The RFC 8058 one-click POST is out of scope by rule 8 (sends to
  arbitrary endpoints) unless the user asks. Gates: 138 Rust tests (2
  new), 47 vitest, tsc, fmt; button verified in the browser mock.

- **2026-10-24 (always-on reliability, ADR 0026):** Quiet hours (N2):
  prefs + crossing-midnight window logic + local time from
  `GetDynamicTimeZoneInformation`, wired into the toast decision with an
  OTP exception, Settings UI with two time selects (verified in the browser
  mock: 10:00 PM–6:30 AM round-trips). Sleep/resume catch-up (X2, partial):
  clock-jump detector (wall vs monotonic, 90 s grace, unit-tested) runs a
  quiet sync on every account after wake. Crash logs (V4):
  tracing-appender rolling daily files with 7-day pruning, panic hook,
  `open_logs_dir` command (full rule-12 wiring: build.rs, capability,
  security tests) and a Settings → About button. Gates: 136 Rust tests
  (3 new), 47 vitest, tsc, fmt, cargo check, browser-mock settings check.

- **2026-10-24 (rendering, `f58be1c`):** Fix the glitches seen when switching
  threads and views. Root causes: the reader rendered the previous thread's
  messages until the new fetch landed (`msgs` was never scoped to a thread);
  the list resource kept the previous label's rows visible during a view
  switch; a reused message row kept the old sanitized body; the reader kept
  its scroll position across threads; and the selection scope keyed on the
  raw query, clearing selection and scroll on every keystroke. Fixes: thread-
  owned `msgs` with an 8-thread LRU cache, a view-context gate on `rows()`
  (tick-excluded so background sync doesn't flash skeletons), doc/height drop
  on `messageId` change in EmailFrame, reader scroll reset keyed on the
  message-id list, and selection scope on the debounced query. Verified in
  the browser mock (same-tick subject check, Inbox→Sent, cache revisit,
  empty state); tsc + 47 vitest. Checked and deliberately NOT changed:
  `<For>` over virtual items (tanstack reuses measurement objects, so no DOM
  churn on scroll).

- **2026-10-24 (hardening, branch `chore/hardening-ci-docs`):** Security and
  engineering-health pass, no feature changes. `xlsx` 0.18.5 → 0.20.3
  (SheetJS CDN) clearing two high advisories on the untrusted-attachment
  parser; CI collapsed to one Windows job + `cargo fmt --all --check` +
  `pnpm audit --audit-level high`, release pipeline Windows-only without the
  duplicate Linux pre-check; rustfmt drift cleared repo-wide; M1 markers
  (`startup ready`, `window shown`; `toast shown` already existed) and
  `scripts/measure.ps1`; `PRAGMA optimize` + FTS5 `merge` after delta-sync
  passes that changed something (H3 slice, non-fatal); `docs/VERIFY-LIVE.md`
  live-session checklist. Verified in passing: unread counts are live from
  the cache and the store's production paths have no unwraps.
  Gates on this branch: pnpm typecheck, 47 vitest, `cargo check`, targeted
  `cargo test store::`, `cargo fmt --check` after the edits; full suite runs
  in CI. Docs refreshed to HEAD truth (STATUS: icon done, CI done, unread-lag
  bug closed, v0.2.1).

- **2026-10-23 (v0.2.0 release):** Brand app icon suite, attachment preview modal,
  undo send grace window, contact auto-complete in compose, thread context menu,
  quick reply bar, resizable 2-pane splitter, search syntax completion, and draft
  editing fixes.
  Acceptance:
  - Attachment preview: Images (zoom/pan), embedded Chromium PDF viewer, UTF-8 text/code
    viewer with line wrap, HTML5 audio/video, fallback file cards, zero-temp-file streaming
    (`get_attachment_data` IPC), and strict `URL.revokeObjectURL()` memory cleanup.
  - Undo Send: 5-10s grace window holding message in memory with instant undo on snackbar.
  - Contacts auto-complete: Fuzzy typeahead across To/Cc/Bcc querying local SQLite with
    frequency ranking, keyboard navigation, colored avatars, and elevated z-index stacking.
  - Context menu: Full actions (star, read/unread, important, archive, trash, spam, move to tab,
    copy code/subject/threadId) with snapshot scope protection and gold active indicators.
  - Smooth updates: Optimistic mutations without reader flashing or full component reload.
  - Tauri v2 capability enforcement: All IPC commands in sync between `build.rs`, `commands.rs`,
    and `capabilities/default.json`.
  - Result: 132 Rust unit tests, 47 UI unit tests, zero Clippy warnings, typecheck/build clean.


- **2026-10-22 (bulk selection/search, working tree):** User requested
  selecting conversations, Select all, bulk mark-read, long-list efficiency
  and better search. Implement a frozen key-only Rust snapshot for every
  matching cached folder/category/local search result; the renderer keeps a
  token, count and unchecked exceptions. Gmail-only queries select loaded
  results explicitly. Keep virtual rendering, check membership only for
  loaded rows; process ten read operations per batch, offer Stop, retain
  failures and clear selections on view changes. Search: safe quick filters,
  clear action, stale-result isolation and retry. Acceptance: offline scope,
  account, exclusion, snapshot and filter regression tests; build/typecheck,
  Clippy and browser-mock flows. No real Google writes during verification.
  Result: 131 offline Rust tests, 43 UI tests, typecheck/build and all-target
  Clippy (`-D warnings`) pass. New Rust modules pass rustfmt; existing global
  format drift remains. Browser mock: 10,000 selected with 21 rendered rows;
  scrolling requests only offset 200, stays at its scroll position, and
  checks new rows (34 rendered including overscan). Fixed cursor-follow
  reacting to row-count changes, which had reset scrolling on page append.
  Bulk exclusions, Stop, failure retention, scope reset and search retry
  were exercised. Current entry: 214.93 kB / 71.83 kB gzip; compose remains
  deferred (393.64 kB). No native performance or live Gmail-write claim.

- **2026-12-06 (`feat/modernize-optimize`):** 4-wave modernization, caching, UI/UX polish, and daily-driver completion:
  - *Wave 1 (Cache & Perf)*: Migration 12 (`last_opened_at`, covering indexes); two-phase query pushdown in `list_threads_in` and `search_page`; batched attachments in `get_thread`; LRU `evict_bodies_to_budget`, `compact_cache` (`VACUUM` + `PRAGMA optimize`), `quick_check`, `shrink_memory`, and `rebuild_fts`; 24-entry `RenderCache` in `commands/mail.rs`; 120 s tray `schedule_idle_trim` in `window.rs`; instant `imap_reconnect` wakeup on wake/network restore.
  - *Wave 2 (UI/UX & Demo Mock)*: Adaptive 2-line split-pane `ThreadList` rows (`< 680 px`) with floating gradient `HoverTray`; Compose `RecipientChips` pills with debounced autocomplete + idle chunk preload & dismissible `ErrorBoundary`/`Suspense` fallback; Reader `Unsubscribe` header line spacing & resolved label chips; sticky `SettingsPanel` category tabs + Cache maintenance controls; search pill single focus ring, grouped `ShortcutsHelp`, dark-mode plain-text & inline `System-Diagram.svg` mock fixes.
  - *Wave 3 (Features & Multi-Account)*: `create_label` Rust command (`POST /labels` + `Store::upsert_label` + IPC capability allowlist) & `LabelPicker` modal (`l`); Archive in user labels + Trash/Spam recovery (`Move to Inbox` / `Not spam`); bulk triage in `SelectionToolbar` (`Archive`, `Star`, `Trash`); multi-message conversation folding (`Expand all` / `Collapse all`) in `Reader`; `Ctrl+0..9` account switching and unified inbox account color stripes.
  - *Wave 4 (Modularization & Docs)*: Split `store/mod.rs` into `accounts.rs`, `labels.rs`, `maintenance.rs`, `messages.rs`, `tests.rs`; extracted `build-palette.ts`, `use-selection.ts`, `use-compose.ts`, `use-thread-actions.ts` from `App.tsx`; updated `STATUS.md`, `PLAN.md`, and wrote ADR 0029.

- **2026-10-22 (reading layout, working tree):** Make the existing layout
  preference easy to find at the top of Settings, with explicit Side pane,
  Full view and Below list choices and descriptions. Keep the saved preference,
  responsive fallback and Back-to-list behavior. Acceptance: UI build/tests;
  browser mock checks for switching, reload persistence and returning to the list.
  Result: side/full modes, saved selection, native radio keyboard navigation
  and Back-to-list verified with the browser mock. Responsive fallback has
  offline coverage. The browser resize tool did not provide the requested
  tall viewport, so below-list stacking was not visually confirmed.

- **2026-10-22 (working tree):** Continue local polish: accept split
  alphanumeric verification codes; infer unnamed accounts from cached own
  SENT messages. Add Google name/photo on sign-in and account reconnect
  (user approved `openid profile` and Google's profile/photo endpoints;
  ADR 0023). Acceptance: offline tests for detector negatives, name override
  preservation, safe/bounded avatar handling and migration preservation;
  UI build/tests and Rust tests/Clippy. Live Google consent is left to the user.
  Startup optimization: split the rich compose editor out of the inbox entry
  chunk (baseline after profile changes: 595.65 kB / 192.14 kB gzip); show a
  loading sheet until the local compose module is ready.
  Result: 203.90 kB / 68.24 kB gzip entry, separate 393.64 kB compose chunk
  (66% smaller entry, not a measured launch-time improvement). Gates: 128
  offline Rust unit tests, 39 UI tests, build/typecheck and all-target Clippy
  with `-D warnings` pass. Browser inspection was blocked by tool approval;
  real Google sign-in was not exercised. Full fmt check finds pre-existing
  repository formatting drift; no broad formatting rewrite was made.

- **2026-10-21 (night, 2):** `503baa5` history download v2 (stall fix, exact count,
  resumable queue, Retry), attachments policy and on-disk store, per-account page.
  `f0af3d7` one "Download to this PC" range (drops `offline_days`, migration 7).
  `498cf18` TipTap rich compose with attachments, forward files and signatures.
  Gates: 112 Rust tests, clippy clean, 38 vitest, build OK.
- **2026-10-21 (late night):** `5a375d5` migration 5. `79cfd04` taskbar
  overlay + tray unread badge; codes copied with clipboard-history/cloud
  exclusion formats. `a26a03b` reading pane modes (right/bottom/full page).
  `a5ee937` Gmail server search merged with local FTS (local operator
  parser). `31f6643` Ctrl+K command palette. `feee336` compose, reply,
  reply all, forward, Gmail drafts autosave, undo send, `mailto:`. Gates:
  107 Rust tests, 34 UI tests, clippy clean. DB encryption documented as
  the next step (SECURITY.md), not built.

- **2026-10-21 (night):** `66dcd8a` settings crash, infinite scroll, body
  retry. `15529c1` safe rendering (Rust sanitizer, sandboxed srcdoc frame,
  hash-pinned script, image proxy, trackers), attachments, reading prefs,
  IPC validation. `1e2bfdc` quiet background checks (ADR 0016). `d75fa4c`
  per-command IPC allowlist (ADR 0017). `38b1870` multi-account, unified
  inbox, onboarding, resumable history download (ADRs 0012, 0014, 0018).
  Migration 5 re-queues the real download for accounts the old capped
  backfill had marked done. Audits: `cargo audit` clean (5 Linux-only
  warnings), `pnpm audit` clean.

- **2026-10-21 (evening):** Docs refresh: STATUS.md (honest feature
  matrix), ROADMAP.md (prioritized catalog), WORKFLOW.md, ARCHITECTURE.md
  rewritten for the current code (sync state machine, IPC list, multi-account
  target), DESIGN.md (current UI + planned layouts), ADRs 0006–0014.

- **2026-10-21 (later):** Fixed the OTP panic (byte index inside a NBSP in
  `in_url_token`; it killed the first sync, leaving 7 messages and a stuck
  "Checking for mail…"). Rewrote first sync. Measured with
  `examples/sync_bench` on the user's PC/account: old path (list 60 days, `raw`
  at 6 in flight, UI refresh only at the end) showed rows after 8.8–20.0 s
  (116 messages, 5.7–6.1 MB); new path lists the 50 newest INBOX ids (0.4 s)
  and fetches their metadata in one batch call (0.6 s), so the first 50 rows
  show after ≈1.0 s. Single metadata gets would take 2.6–3.2 s. In the running app (debug build, including token refresh, profile and SQLite writes) the log said `first page ready count=50 ms=2386`, then `backfill done count=100 ms=1750`. UI: dialog,
  snackbars with Undo, account menu, settings sheet, sync chip + activity,
  skeletons, empty states, density, hover actions.
- **2026-10-21:** Phase 0 done. Phase 1 core implemented and compiling with
  unit tests; waiting on the user's OAuth client to run end to end.
