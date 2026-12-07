# Changelog

All notable changes to Pulse Mail are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/); versions are `0.x.y` until
the 1.0 hardening milestone. Released binaries are on
[GitHub Releases](https://github.com/abdallahsaber065/pulse-mail/releases).

## [0.5.0] — 2026-12-07

Faster, smoother daily-driver mail triage, smarter verification codes, and a
complete in-app update experience.

### Added

- **Full in-app updates**: Check for updates manually or automatically (on startup and at most once a day when you open the window — never polling in the background), watch live download progress, read release notes in an in-app update dialog, and restart & install whenever you're ready. Control auto-checks and background downloads from **Settings → System → Updates**, the system tray menu, or the Command Palette (`Ctrl+K`).
- **Auto-mark verification mail as read**: Copying a one-time code (from a list chip, reader banner, right-click menu, `Shift+C`, Command Palette, or native Windows/Linux notification toast) or opening a sign-in link automatically marks unread verification mail as read, with a one-click **Undo** (toggleable in **Settings → Alerts → Verification codes**).
- **Custom label creation & searchable Label Picker (`l`)**: Create new Gmail labels right inside the label picker and toggle labels on any conversation without leaving the keyboard.
- **Bulk triage & recovery actions**: Bulk **Archive**, **Star**, **Read**, **Unread**, and **Trash** from the selection bar, **Archive** inside custom labels to remove that label with Undo, and **Move to Inbox** / **Not spam** recovery in Trash and Spam.
- **Multi-message thread folding**: Older read messages in long conversations fold into compact summary cards with **Expand all / Collapse all**.
- **Multi-account shortcuts & inbox color stripes**: Jump between accounts with `Ctrl+0` (All inboxes) and `Ctrl+1…9`, with subtle color stripes identifying each account in unified inbox views.
- **Cache maintenance tools**: Automatic old-body cleanup when reaching your storage budget, plus **Free up space**, **Compact cache**, and **Rebuild search index** in **Settings → Storage**.

### Changed

- **Zero-lag actions**: Archiving, starring, labeling, and bulk triage commit locally right away and sync to Gmail in the background, so slow networks or ongoing sync never stall clicks or checkboxes. If Gmail rejects a change, Pulse Mail reverts it and tells you clearly.
- **Smoother navigation & rendering**: Hovering or moving through the list preloads conversations, revisiting emails remembers frame height without layout jumps, split-pane triage automatically advances to the next conversation after archive/trash/spam, and switching folders remembers your scroll position.
- **Modernized split-pane & Compose polish**: Adaptive 2-line rows in narrow split-pane mode, floating hover action trays, recipient pills with autocomplete in Compose, sticky Settings tabs, grouped keyboard shortcut help (`?`), and improved attachment preview zoom controls.
- **Faster wake & reconnect**: Returning from sleep or offline immediately reconnects real-time mail push instead of waiting for backoff, and idle tray memory trims automatically after hiding the window.

## [0.4.4] — 2026-11-01

### Changed

- **Google sign-in keeps itself alive**: when Google issues a renewed sign-in credential, Pulse Mail now saves and uses it instead of failing at the next refresh. A reconnect made elsewhere (another window, a dev build) is picked up without restarting the app.
- **Clearer sign-in diagnosis**: the local log now records Google's own reason for a rejected token, and warns at sign-in when Google sets a time limit on the credential (the usual cause is a Cloud project still in "Testing").
- **One credential owner per account**: a reconnect updates the account's existing token manager instead of adding a second copy, so an older session can no longer overwrite the newer sign-in, and signing out during a refresh can no longer bring the removed credential back.

### Changed

- Public site canonical URL is https://pulsemail.abdallahsaber.eu.cc/
  (the old GitHub Pages URL redirects there).

## [0.4.3] — 2026-10-28

Eliminate idle background CPU usage when minimized or closed to the system tray.

### Changed

- **Zero-spin background idle**: The status connection heartbeat dot now pulses 3 times upon connection changes and then rests, eliminating continuous compositor repaints.
- **Background webview suspension**: All CSS animations pause and sandboxed email reader iframes suspend rendering while the window is hidden or minimized to the tray.
- **Clarified window close options**: Settings now clearly distinguish between "Hide window (faster reopen)" and "Destroy window (0% CPU, lowest RAM)".

## [0.4.1] — 2026-10-27

Install from GitHub, sign in with Google — no Cloud project of your own.
v0.4.0 installers did not include that client.

### Added

- **Sign-in from the installer.** Official GitHub builds (Windows, macOS
  Apple Silicon, Linux) now include this project's Google Desktop client, so
  **Sign in with Google** works without creating a Cloud project. Google
  still shows an “unverified app” warning — expected, and capped at about
  100 users until verification finishes. A `google-oauth-client.json` in
  the app config dir still overrides the baked-in client. Source builds
  still need your own client.
- **Website.** Home, privacy policy, and terms at
  https://abdallahsaber065.github.io/pulse-mail/ — static files, no cookies
  or analytics.
- **Demo mailbox for contributors.** `pnpm dev` (or `PULSE_MAIL_DEMO=1 pnpm
  tauri dev`) runs the UI against invented mail, including a Northwind
  verification-code thread. Off in every release build.

### Changed

- README rewritten for people downloading the app: demo GIF, download table,
  honest OAuth / ~100-user note, and a short privacy section.
- Landing page restyled to match the app (window-framed screenshots, a
  screenshot gallery, download buttons that stay readable in light and dark).

## [0.4.0] — 2026-10-24

### Added

- **Self-update** (Settings → About): Pulse Mail checks GitHub Releases for
  a newer version once after launch (or on demand), can download it in the
  background, and notifies you — installing always waits for your click.
  Artifacts are signature-verified. Both behaviors are configurable, and
  the only server contacted is this project's own GitHub Releases (ADR 0027).

- **Linux and macOS (Apple Silicon) support**: the app now builds, tests and
  ships for all three platforms on every release. Linux gets freedesktop
  notifications with "Copy code" / "Open" actions (pure-Rust zbus, no
  libdbus); macOS gets banner notifications (buttons need a signed bundle —
  later), a dock unread badge (already present) and the full sync engine.
  Quiet hours use the system local time on every platform via
  `localtime_r` on unix. CI compiles and tests all three platforms on every
  PR; Apple Intel (x86_64 Mac) is excluded from the pipelines.

### Changed

- **Search no longer freezes the app**: list, search and tab-count queries
  run on a background thread instead of the UI's main thread, and SQLite's
  page cache grew to 20 MB so repeated searches stay fast on big mailboxes
  (the tray-only RAM target moved to ≤ 50 MB to match).
- **Search starts at two characters** (like Gmail; one CJK/Arabic character
  still works), so the first keystroke no longer triggers the heaviest scan
  for the least information. Results, ordering and paging are unchanged
  while large result sets now paginate through a much cheaper query plan.
- CI caches Rust builds even when a job fails (`cache-on-failure`), so
  fix-and-retry loops start warm.

## [0.3.0] — 2026-10-24

A reliability, rendering, and performance release: quieter nights, faster
view switches, honest dark mode, and an unsubscribe shortcut.

### Added

- **Quiet hours** (Settings → Notifications): pause notification toasts
  between two local times (30-minute steps, windows may cross midnight).
  Mail keeps syncing and counts stay fresh; verification codes still toast
  unless opted out, because they are time-critical. (ADR 0026)
- **Sleep/resume catch-up**: a clock-jump detector notices when the PC woke
  (wall clock ahead of monotonic time by ≥ 90 s) and immediately runs a
  quiet background sync on every account instead of waiting out the IMAP
  reconnect backoff. (ADR 0026; the IMAP re-handshake itself still follows
  its backoff)
- **Local crash logs**: rolling daily log files in
  `%LOCALAPPDATA%\com.abdallah.pulsemail\logs`, pruned to 7 days, with a
  panic hook recording every panic. Settings → About → "Open logs folder".
  Logs never contain message bodies or tokens. (ADR 0026)
- **Unsubscribe button** (reader header): messages carrying a
  `List-Unsubscribe` header offer one click to the sender's web link
  (system browser) or mailto (pre-filled compose), through the usual
  phishing-checked link path. The RFC 8058 one-click POST is deliberately
  not implemented (it contacts arbitrary sender endpoints).
- **Measurement tooling**: `startup ready` / `window shown` / `toast shown`
  log markers and `scripts/measure.ps1` (app + WebView2 memory sampling)
  for the performance targets in `docs/PLAN.md`.

### Changed

- **Faster view switches**: the first page of a folder/tab is now 50 rows
  (older rows still load on scroll), and the last 8 view results stay
  cached in memory — revisiting a category, label or account renders
  instantly while a background refresh updates unread flags.
- **Search typing is calmer**: the selection and list scroll no longer
  reset on every keystroke, only on an executed view change.
- **Quieter read-on-open**: opening a conversation (row click, toast,
  deep link) marks it read without a snackbar; explicit mark-read actions
  keep their confirmation.
- Database: `PRAGMA optimize` + FTS5 incremental merge run after sync
  passes that changed something, keeping search fast on long uptimes.
- CI is a single Windows job (matching the shipping platform) with
  `cargo fmt --check` and `pnpm audit` gates; the release pipeline builds
  the Windows NSIS installer. Native macOS/Linux support is not implemented
  yet (planned next).

### Fixed

- **No more wrong-content flashes when switching**: the reader can no
  longer show the previous thread's messages under a new selection, the
  list no longer shows the previous folder's rows mid-load, a reused
  message row drops the old body immediately, and the reader scroll resets
  per thread while same-thread refreshes keep the reading position.
- **Dark mode for mail is readable in both modes**: smart dark no longer
  renders washed-out light text on a white canvas (the invert filter does
  not apply to the propagated canvas background — the canvas is now set to
  its final dark color directly), and "original colors" renders white mail
  as a white card instead of dark-on-dark.
- **Opening mail from a notification now marks it read** (row clicks
  already did; the toast and deep-link paths now share the same behavior).
- Security: `xlsx` upgraded 0.18.5 → 0.20.3 from the SheetJS CDN, clearing
  two high advisories (ReDoS, prototype pollution) in the untrusted
  attachment preview path. `pnpm audit` is clean.
- Repository-wide rustfmt drift cleared and gated in CI.

## [0.2.1] — 2026-10-24

- Default "All" inbox tab, dark reader contrast tuning, non-sensitive demo
  data, GitHub Sponsors, project-level OAuth client support.

## [0.2.0] — 2026-10-23

- Brand icon suite, on-demand attachment previews (images/PDF/Office/media,
  zero temp files), undo send grace window, contact autocomplete in
  compose, thread context menu, inline quick reply, resizable split view,
  search syntax guide, Gmail draft editing.
