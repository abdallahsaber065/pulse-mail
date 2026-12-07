import { For, onCleanup, onMount, Show } from "solid-js";
import Icon from "./Icon";
import { api } from "../lib/api";
import { formatSize } from "../lib/format";
import { downloadPercent, parseReleaseNotes } from "../lib/update";
import type { UpdateState } from "../lib/types";

interface Props {
  state: UpdateState;
  onCheck(): void;
  onDownload(): void;
  onInstall(): void;
  onDismiss(): void;
  onClose(): void;
}

export default function UpdateDialog(p: Props) {
  onMount(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        p.onClose();
      }
    };
    window.addEventListener("keydown", onKey, true);
    onCleanup(() => window.removeEventListener("keydown", onKey, true));
  });

  const pct = () => downloadPercent(p.state.downloadedBytes, p.state.totalBytes);
  const blocks = () => parseReleaseNotes(p.state.notes);
  const busy = () => p.state.phase === "checking" || p.state.phase === "installing";
  const title = () => {
    const ver = p.state.version;
    if (ver) {
      if (p.state.phase === "ready") return `Pulse Mail v${ver} is ready`;
      if (p.state.phase === "downloading") return `Downloading Pulse Mail v${ver}`;
      if (p.state.phase === "installing") return `Installing Pulse Mail v${ver}`;
      return `Pulse Mail v${ver} is available`;
    }
    if (p.state.phase === "upToDate") return "Pulse Mail is up to date";
    if (p.state.phase === "checking") return "Checking for updates…";
    return "Software updates";
  };
  const openReleasePage = () => {
    const url = p.state.releaseUrl ?? "https://github.com/abdallahsaber065/pulse-mail/releases/latest";
    void api.openExternal(url);
  };

  return (
    <div class="fixed inset-0 z-50 grid place-items-center p-4" role="dialog" aria-modal="true" aria-labelledby="update-dialog-title">
      <div class="absolute inset-0 bg-black/40 animate-fade-in" onClick={p.onClose} />
      <div class="relative z-10 flex max-h-[82vh] w-full max-w-[480px] flex-col overflow-hidden rounded-3xl bg-surface-high text-text shadow-2xl ring-1 ring-black/10 dark:ring-white/10 animate-pop-in">
        {/* Header */}
        <header class="flex items-start gap-3 border-b border-divider px-6 pb-4 pt-5">
          <div class="grid size-11 shrink-0 place-items-center rounded-2xl bg-secondary-container text-primary">
            <Icon name={p.state.phase === "ready" ? "checkCircle" : p.state.phase === "error" ? "error" : "cloudDownload"} size={24} />
          </div>
          <div class="min-w-0 flex-1">
            <h2 id="update-dialog-title" class="font-display text-lg font-medium text-text">
              {title()}
            </h2>
            <div class="mt-0.5 flex flex-wrap items-center gap-2 text-xs text-muted">
              <span>
                v{p.state.currentVersion}
                <Show when={p.state.version}>{(v) => ` → v${v()}`}</Show>
              </span>
              <span class="inline-flex items-center gap-1 rounded-full bg-surface-container px-2 py-0.5 text-[11px] font-medium text-primary">
                <Icon name="shield" size={12} /> Signed release
              </span>
            </div>
          </div>
          <button
            type="button"
            class="grid size-9 shrink-0 place-items-center rounded-full text-muted hover:bg-hover"
            onClick={p.onClose}
            aria-label="Close"
            title="Close (Esc)"
          >
            <Icon name="close" size={20} />
          </button>
        </header>

        {/* Body */}
        <div class="flex-1 space-y-4 overflow-y-auto px-6 py-4">
          <Show when={p.state.phase === "downloading"}>
            <div class="rounded-2xl bg-surface-container p-4">
              <div class="mb-2 flex items-center justify-between text-xs">
                <span class="font-medium text-text">Downloading & verifying signature…</span>
                <span class="tabular-nums text-muted">
                  <Show when={pct() !== null} fallback={formatSize(p.state.downloadedBytes)}>
                    {pct()}% · {formatSize(p.state.downloadedBytes)} / {formatSize(p.state.totalBytes!)}
                  </Show>
                </span>
              </div>
              <div class="h-2 w-full overflow-hidden rounded-full bg-divider">
                <div
                  class="h-full rounded-full bg-primary transition-[width] duration-150"
                  style={{ width: `${pct() ?? 15}%` }}
                />
              </div>
              <p class="mt-2 text-xs text-muted">
                You can hide this dialog and keep reading mail — we'll prompt you to restart once the download finishes.
              </p>
            </div>
          </Show>

          <Show when={p.state.phase === "ready"}>
            <div class="flex items-start gap-2.5 rounded-2xl bg-otp-container/60 px-4 py-3 text-xs text-otp">
              <Icon name="checkCircle" size={18} class="mt-0.5 shrink-0" />
              <div>
                <div class="font-semibold">Downloaded and signature-verified</div>
                <div class="mt-0.5 opacity-90">
                  Restart Pulse Mail whenever you're ready to finish installing v{p.state.version}. Your local mail cache is preserved.
                </div>
              </div>
            </div>
          </Show>

          <Show when={p.state.phase === "installing"}>
            <div class="flex items-center gap-3 rounded-2xl bg-surface-container px-4 py-3 text-sm text-text">
              <span class="inline-block size-4 animate-spin rounded-full border-2 border-primary border-t-transparent" />
              <span>Closing sync safely and launching the installer…</span>
            </div>
          </Show>

          <Show when={p.state.phase === "error" && p.state.error}>
            <div class="rounded-2xl bg-danger/10 px-4 py-3 text-xs text-danger">
              <div class="font-medium">{p.state.error}</div>
            </div>
          </Show>

          <Show when={!p.state.canAutoInstall && p.state.version}>
            <div class="rounded-2xl bg-surface-container px-4 py-3 text-xs text-muted">
              This Linux package format updates via your package manager or the latest release installer on GitHub.
            </div>
          </Show>

          <Show when={p.state.version}>
            <div>
              <div class="mb-2 flex items-center justify-between">
                <span class="text-xs font-medium uppercase tracking-wide text-muted">What's new</span>
                <button
                  type="button"
                  class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-xs font-medium text-primary hover:bg-primary/10"
                  onClick={openReleasePage}
                >
                  <span>View on GitHub</span>
                  <Icon name="openExternal" size={13} />
                </button>
              </div>
              <Show
                when={blocks().length > 0}
                fallback={
                  <p class="rounded-2xl bg-surface-container px-4 py-3 text-xs text-muted">
                    Full release notes are available on the GitHub Releases page for v{p.state.version}.
                  </p>
                }
              >
                <div class="space-y-1.5 rounded-2xl bg-surface-container px-4 py-3 text-xs leading-relaxed text-text">
                  <For each={blocks()}>
                    {(b) => (
                      <Show
                        when={b.kind === "heading"}
                        fallback={
                          <Show
                            when={b.kind === "bullet"}
                            fallback={<p class="text-muted">{b.text}</p>}
                          >
                            <div class="flex gap-2">
                              <span class="mt-1.5 size-1.5 shrink-0 rounded-full bg-primary/70" />
                              <span>{b.text}</span>
                            </div>
                          </Show>
                        }
                      >
                        <div class="pt-1 font-semibold text-text first:pt-0">{b.text}</div>
                      </Show>
                    )}
                  </For>
                </div>
              </Show>
            </div>
          </Show>

          <Show when={!p.state.version && p.state.phase === "upToDate"}>
            <p class="text-sm text-muted">
              You're running the latest release of Pulse Mail (v{p.state.currentVersion}).
            </p>
          </Show>
        </div>

        {/* Footer */}
        <footer class="flex flex-wrap items-center justify-end gap-2 border-t border-divider px-6 py-3.5">
          <Show when={p.state.phase === "available"}>
            <button
              type="button"
              class="h-9 rounded-full px-4 text-xs font-medium text-muted hover:bg-hover"
              onClick={() => {
                p.onDismiss();
                p.onClose();
              }}
            >
              Later
            </button>
            <Show
              when={p.state.canAutoInstall}
              fallback={
                <button
                  type="button"
                  class="flex h-9 items-center gap-1.5 rounded-full bg-primary px-4 text-xs font-medium text-on-primary hover:brightness-110"
                  onClick={openReleasePage}
                >
                  <Icon name="openExternal" size={15} /> Open Releases
                </button>
              }
            >
              <button
                type="button"
                class="flex h-9 items-center gap-1.5 rounded-full border border-outline px-4 text-xs font-medium text-text hover:bg-hover"
                onClick={p.onDownload}
              >
                <Icon name="download" size={16} /> Download
              </button>
              <button
                type="button"
                class="flex h-9 items-center gap-1.5 rounded-full bg-primary px-4 text-xs font-medium text-on-primary hover:brightness-110"
                onClick={p.onInstall}
              >
                <Icon name="cloudDownload" size={16} /> Download & install
              </button>
            </Show>
          </Show>

          <Show when={p.state.phase === "downloading"}>
            <button
              type="button"
              class="h-9 rounded-full bg-surface-container px-4 text-xs font-medium text-text hover:bg-hover"
              onClick={p.onClose}
            >
              Hide to background
            </button>
          </Show>

          <Show when={p.state.phase === "ready"}>
            <button
              type="button"
              class="h-9 rounded-full px-4 text-xs font-medium text-muted hover:bg-hover"
              onClick={() => {
                p.onDismiss();
                p.onClose();
              }}
            >
              Later
            </button>
            <button
              type="button"
              class="flex h-9 items-center gap-1.5 rounded-full bg-primary px-5 text-xs font-medium text-on-primary hover:brightness-110 disabled:opacity-50"
              disabled={busy()}
              onClick={p.onInstall}
            >
              <Icon name="refresh" size={16} /> Restart & install
            </button>
          </Show>

          <Show when={p.state.phase === "error"}>
            <button
              type="button"
              class="h-9 rounded-full px-4 text-xs font-medium text-muted hover:bg-hover"
              onClick={openReleasePage}
            >
              Download manually
            </button>
            <button
              type="button"
              class="flex h-9 items-center gap-1.5 rounded-full bg-primary px-4 text-xs font-medium text-on-primary hover:brightness-110"
              onClick={() => (p.state.version ? p.onDownload() : p.onCheck())}
            >
              <Icon name="refresh" size={15} /> Try again
            </button>
          </Show>

          <Show when={p.state.phase === "idle" || p.state.phase === "upToDate" || p.state.phase === "checking"}>
            <button
              type="button"
              class="h-9 rounded-full px-4 text-xs font-medium text-muted hover:bg-hover"
              onClick={p.onClose}
            >
              Close
            </button>
            <button
              type="button"
              class="flex h-9 items-center gap-1.5 rounded-full bg-primary px-4 text-xs font-medium text-on-primary hover:brightness-110 disabled:opacity-50"
              disabled={busy()}
              onClick={p.onCheck}
            >
              <Icon name="refresh" size={15} class={p.state.phase === "checking" ? "animate-spin-slow" : ""} />
              {p.state.phase === "checking" ? "Checking…" : "Check now"}
            </button>
          </Show>
        </footer>
      </div>
    </div>
  );
}
