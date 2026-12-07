import { createVirtualizer } from "@tanstack/solid-virtual";
import { createEffect, createSignal, For, Index, on, onCleanup, onMount, Show } from "solid-js";
import Icon, { type IconName } from "./Icon";
import ThreadContextMenu from "./ThreadContextMenu";
import { listDate } from "../lib/format";
import { prefs } from "../lib/prefs";
import type { Category, ThreadRow } from "../lib/types";

export interface RowActions {
  archive?(t: ThreadRow): void;
  archiveTitle?: string;
  untrash?(t: ThreadRow): void;
  notSpam?(t: ThreadRow): void;
  labelPicker?(t: ThreadRow): void;
  trash(t: ThreadRow): void;
  markSpam(t: ThreadRow): void;
  toggleRead(t: ThreadRow): void;
  toggleStar(t: ThreadRow): void;
  toggleImportant(t: ThreadRow): void;
  moveToCategory?(t: ThreadRow, c: Category): void;
}

interface Props {
  threads: ThreadRow[];
  selectedId: string | null;
  cursor: number;
  /** Nothing cached yet and a fetch is running: show skeleton rows. */
  loading: boolean;
  empty: { icon: IconName; title: string; hint: string };
  actions: RowActions;
  isChecked(t: ThreadRow): boolean;
  onCheck(t: ThreadRow): void;
  selectionDisabled: boolean;
  viewKey: string;
  inInbox?: boolean;
  /** Narrow split pane: switch to 2-line rows. */
  compactLayout?: boolean;
  /** Account colors keyed by accountId (shown as a left accent stripe in unified inbox). */
  accountColors?: Record<number, string>;
  onOpen(t: ThreadRow, index: number): void;
  onCopyCode(code: string, thread: ThreadRow): void;
  /** Quietly prefetch a thread on hover/cursor focus so opening is instantaneous. */
  onPrefetch?(t: ThreadRow): void;
  /** The user scrolled near the bottom: load the next page if there is one. */
  onEndReached?(): void;
}

const SCROLL_CACHE_MAX = 12;

function Skeleton(p: { height: number; compact: boolean }) {
  const widths = [62, 48, 75, 55, 68, 42, 80, 58, 70, 50, 64, 46];
  return (
    <div aria-hidden="true">
      <Index each={widths}>
        {(w, i) => (
          <div class="flex items-center gap-3 border-b border-divider pl-4 pr-3" style={{ height: `${p.height}px` }}>
            <div class="skeleton size-4 shrink-0 rounded" />
            <Show
              when={!p.compact}
              fallback={
                <div class="flex min-w-0 flex-1 flex-col gap-1.5">
                  <div class="flex items-center justify-between gap-2">
                    <div class="skeleton h-3 w-32 rounded-full" style={{ "animation-delay": `${i * 60}ms` }} />
                    <div class="skeleton h-3 w-12 rounded-full" />
                  </div>
                  <div class="skeleton h-3 rounded-full" style={{ width: `${w()}%`, "animation-delay": `${i * 60}ms` }} />
                </div>
              }
            >
              <div class="skeleton h-3 w-36 rounded-full" style={{ "animation-delay": `${i * 60}ms` }} />
              <div class="skeleton h-3 rounded-full" style={{ width: `${w()}%`, "animation-delay": `${i * 60}ms` }} />
              <div class="skeleton ml-auto h-3 w-12 rounded-full" />
            </Show>
          </div>
        )}
      </Index>
    </div>
  );
}

export default function ThreadList(p: Props) {
  let scrollEl!: HTMLDivElement;
  const scrollPositions = new Map<string, number>();
  let hoverTimer: ReturnType<typeof setTimeout> | undefined;
  const [copied, setCopied] = createSignal<string | null>(null);
  const [narrowPane, setNarrowPane] = createSignal(false);
  const [contextMenu, setContextMenu] = createSignal<{ x: number; y: number; thread: ThreadRow } | null>(null);

  const schedulePrefetch = (t: ThreadRow) => {
    if (!p.onPrefetch) return;
    clearTimeout(hoverTimer);
    hoverTimer = setTimeout(() => p.onPrefetch?.(t), 90);
  };
  const cancelPrefetch = () => clearTimeout(hoverTimer);
  onCleanup(() => clearTimeout(hoverTimer));

  onMount(() => {
    const checkWidth = () => {
      if (scrollEl) setNarrowPane(scrollEl.clientWidth > 0 && scrollEl.clientWidth < 680);
    };
    checkWidth();
    if (typeof ResizeObserver !== "undefined") {
      const ro = new ResizeObserver(checkWidth);
      ro.observe(scrollEl);
      onCleanup(() => ro.disconnect());
    }
  });

  const isCompact = () => Boolean(p.compactLayout || narrowPane());
  const rowHeight = () => {
    const d = prefs.density();
    if (isCompact()) return d === "compact" ? 66 : d === "comfortable" ? 84 : 74;
    return prefs.rowHeight();
  };

  const virtualizer = createVirtualizer({
    get count() {
      return p.threads.length;
    },
    getScrollElement: () => scrollEl,
    estimateSize: () => rowHeight(),
    overscan: 12,
  });

  // Row height or layout mode changed: re-measure.
  createEffect(() => {
    rowHeight();
    virtualizer.measure();
  });

  // Keep the keyboard cursor in view.
  createEffect(on(() => p.cursor, (cursor) => {
    if (cursor >= 0 && cursor < p.threads.length) virtualizer.scrollToIndex(cursor, { align: "auto" });
  }, { defer: true }));
  // Remember per-folder scroll position when switching views; search always starts at top.
  createEffect(
    on(
      () => p.viewKey,
      (nextKey, prevKey) => {
        if (!scrollEl) return;
        if (prevKey) {
          if (scrollPositions.has(prevKey)) scrollPositions.delete(prevKey);
          else if (scrollPositions.size >= SCROLL_CACHE_MAX) {
            const oldest = scrollPositions.keys().next().value;
            if (oldest !== undefined) scrollPositions.delete(oldest);
          }
          scrollPositions.set(prevKey, scrollEl.scrollTop);
        }
        // viewKey is JSON `[accountView, label, category, searchQ]` — reset on active search.
        let isSearch = false;
        try {
          const parsed = JSON.parse(nextKey);
          isSearch = Array.isArray(parsed) && Boolean(parsed[3]);
        } catch {
          isSearch = false;
        }
        scrollEl.scrollTop = isSearch ? 0 : (scrollPositions.get(nextKey) ?? 0);
      },
    ),
  );

  // Ask for more rows when the last rendered row is close to the end;
  // the caller decides whether anything is left to load.
  createEffect(() => {
    if (p.loading) return;
    const items = virtualizer.getVirtualItems();
    const last = items[items.length - 1];
    if (last && p.threads.length > 0 && last.index >= p.threads.length - 15) p.onEndReached?.();
  });

  const comfy = () => prefs.density() === "comfortable";

  const ActionBtn = (a: { icon: IconName; title: string; onClick(e: MouseEvent): void }) => (
    <button
      class="grid size-7 place-items-center rounded-full text-muted hover:bg-black/10 hover:text-text dark:hover:bg-white/10"
      title={a.title}
      aria-label={a.title}
      onClick={(e) => {
        e.stopPropagation();
        a.onClick(e);
      }}
    >
      <Icon name={a.icon} size={17} />
    </button>
  );

  const OtpPill = (o: { t: ThreadRow }) => (
    <button
      class={`otp-chip flex shrink-0 items-center gap-1 rounded-full px-2 py-0.5 font-mono text-xs font-semibold tracking-wider transition-colors ${
        copied() === o.t.threadId ? "bg-otp text-surface" : "bg-otp-container text-otp hover:brightness-95"
      }`}
      title="Copy verification code (Shift+C)"
      onClick={(e) => {
        e.stopPropagation();
        p.onCopyCode(o.t.otpCode!, o.t);
        const id = o.t.threadId;
        setCopied(id);
        window.setTimeout(() => copied() === id && setCopied(null), 1500);
      }}
    >
      <Icon name={copied() === o.t.threadId ? "checkCircle" : "copy"} size={12} />
      {o.t.otpCode}
    </button>
  );

  const HoverTray = (h: { t: ThreadRow }) => (
    <div class="pointer-events-none absolute right-2 top-1/2 z-20 hidden -translate-y-1/2 items-center gap-0.5 rounded-full border border-divider/80 bg-surface/95 py-0.5 pl-1.5 pr-1 shadow-md backdrop-blur-xs group-hover:pointer-events-auto group-hover:flex dark:bg-surface-high/95">
      <Show when={p.actions.untrash}>
        <ActionBtn icon="unarchive" title="Move to Inbox" onClick={() => p.actions.untrash!(h.t)} />
      </Show>
      <Show when={p.actions.notSpam}>
        <ActionBtn icon="checkCircle" title="Not spam" onClick={() => p.actions.notSpam!(h.t)} />
      </Show>
      <Show when={p.actions.archive}>
        <ActionBtn icon="archive" title={p.actions.archiveTitle ?? "Archive (e)"} onClick={() => p.actions.archive!(h.t)} />
      </Show>
      <Show when={!p.actions.untrash}>
        <ActionBtn icon="trash" title="Move to trash (#)" onClick={() => p.actions.trash(h.t)} />
      </Show>
      <ActionBtn
        icon={h.t.unread ? "markRead" : "markUnread"}
        title={h.t.unread ? "Mark as read (Shift+I)" : "Mark as unread (Shift+U)"}
        onClick={() => p.actions.toggleRead(h.t)}
      />
      <ActionBtn
        icon="more"
        title="More actions"
        onClick={(e) => {
          const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
          setContextMenu({ x: rect.left - 170, y: rect.bottom + 4, thread: h.t });
        }}
      />
    </div>
  );

  return (
    <div ref={scrollEl} class="relative h-full overflow-x-hidden overflow-y-auto" role="list" aria-label="Conversations">
      <Show
        when={p.threads.length > 0}
        fallback={
          <Show
            when={!p.loading}
            fallback={<Skeleton height={rowHeight()} compact={isCompact()} />}
          >
            <div class="grid h-full place-items-center p-8 animate-fade-in">
              <div class="flex max-w-sm flex-col items-center text-center">
                <div class="mb-4 grid size-20 place-items-center rounded-full bg-surface-container text-primary">
                  <Icon name={p.empty.icon} size={40} />
                </div>
                <div class="font-display text-lg text-text">{p.empty.title}</div>
                <div class="mt-1 text-sm text-muted">{p.empty.hint}</div>
              </div>
            </div>
          </Show>
        }
      >
        <div style={{ height: `${virtualizer.getTotalSize()}px`, position: "relative" }}>
          <For each={virtualizer.getVirtualItems()}>
            {(item) => {
              const t = () => p.threads[item.index];
              const selected = () => p.selectedId === t()?.threadId;
              const focused = () => p.cursor === item.index;
              const acctColor = () => p.accountColors?.[t()?.accountId];
              return (
                <Show when={t()}>
                  <div
                    role="listitem"
                    class={`row group absolute left-0 right-0 flex cursor-pointer items-center gap-2 overflow-hidden border-b border-divider pl-2 pr-3 text-sm transition-colors [contain:layout_style] ${
                      selected() || p.isChecked(t()) ? "bg-selected" : t().unread ? "bg-surface" : "bg-surface-dim"
                    } hover:z-10 hover:shadow-[inset_1px_0_0_var(--outline),inset_-1px_0_0_var(--outline),0_1px_2px_rgba(0,0,0,.18)] ${
                      focused() ? "shadow-[inset_3px_0_0_var(--primary)]" : ""
                    }`}
                    style={{ top: `${item.start}px`, height: `${rowHeight()}px` }}
                    onClick={() => p.onOpen(t(), item.index)}
                    onPointerEnter={() => schedulePrefetch(t())}
                    onPointerLeave={cancelPrefetch}
                    onContextMenu={(e) => {
                      e.preventDefault();
                      setContextMenu({ x: e.clientX, y: e.clientY, thread: t() });
                    }}
                  >
                    <Show when={acctColor()}>
                      {(c) => <span class="absolute bottom-1 left-0 top-1 w-[3px] rounded-r-full" style={{ background: c() }} aria-hidden="true" />}
                    </Show>
                    <label class="grid size-7 shrink-0 cursor-pointer place-items-center rounded-full hover:bg-hover" onClick={(e) => e.stopPropagation()}>
                      <input
                        type="checkbox"
                        class="size-4 accent-primary"
                        aria-label={`Select ${t().subject || "conversation"}`}
                        checked={p.isChecked(t())}
                        disabled={p.selectionDisabled}
                        onChange={() => p.onCheck(t())}
                      />
                    </label>
                    <button
                      class={`grid size-7 shrink-0 place-items-center rounded-full hover:bg-black/5 dark:hover:bg-white/10 ${
                        t().starred ? "text-star" : "text-outline hover:text-muted"
                      }`}
                      title={t().starred ? "Unstar (s)" : "Star (s)"}
                      onClick={(e) => {
                        e.stopPropagation();
                        p.actions.toggleStar(t());
                      }}
                    >
                      <Icon name={t().starred ? "starFilled" : "star"} size={17} class="star-pop" />
                    </button>

                    <Show
                      when={isCompact()}
                      fallback={
                        <>
                          <span class={`flex w-44 shrink-0 items-center gap-1 truncate ${t().unread ? "font-bold text-text" : "text-text"}`}>
                            <Show when={t().important}>
                              <button
                                class="shrink-0 text-star hover:opacity-80"
                                title="Marked as important (click to toggle)"
                                aria-label="Important"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  p.actions.toggleImportant(t());
                                }}
                              >
                                <Icon name="important" size={14} />
                              </button>
                            </Show>
                            <span class="truncate">{t().fromName || t().fromEmail}</span>
                            <Show when={t().messageCount > 1}>
                              <span class="ml-1 shrink-0 text-xs font-normal text-faint">{t().messageCount}</span>
                            </Show>
                          </span>
                          <span class={`flex min-w-0 flex-1 gap-2 ${comfy() ? "flex-col justify-center gap-0" : "items-center"}`}>
                            <span class="flex min-w-0 items-center gap-2">
                              <Show when={t().otpCode}>
                                <OtpPill t={t()} />
                              </Show>
                              <span class="truncate">
                                <span class={t().unread ? "font-bold" : ""}>{t().subject || "(no subject)"}</span>
                                <Show when={!comfy()}>
                                  <span class="text-faint"> - {t().snippet}</span>
                                </Show>
                              </span>
                            </span>
                            <Show when={comfy()}>
                              <span class="truncate text-xs text-faint">{t().snippet}</span>
                            </Show>
                          </span>
                          <span class={`w-20 shrink-0 pl-2 text-right text-xs tabular-nums group-hover:opacity-0 ${t().unread ? "font-bold text-text" : "text-faint"}`}>
                            {listDate(t().internalDate)}
                          </span>
                        </>
                      }
                    >
                      <div class="flex min-w-0 flex-1 flex-col justify-center gap-0.5 py-1">
                        <div class="flex min-w-0 items-center gap-1.5">
                          <Show when={t().important}>
                            <button
                              class="shrink-0 text-star hover:opacity-80"
                              title="Marked as important (click to toggle)"
                              aria-label="Important"
                              onClick={(e) => {
                                e.stopPropagation();
                                p.actions.toggleImportant(t());
                              }}
                            >
                              <Icon name="important" size={13} />
                            </button>
                          </Show>
                          <span class={`min-w-0 truncate text-[13px] ${t().unread ? "font-bold text-text" : "font-medium text-text"}`}>
                            {t().fromName || t().fromEmail}
                          </span>
                          <Show when={t().messageCount > 1}>
                            <span class="shrink-0 rounded bg-surface-container px-1 text-[11px] font-normal text-faint">{t().messageCount}</span>
                          </Show>
                          <span class="ml-auto flex shrink-0 items-center gap-2 pl-1">
                            <Show when={t().otpCode}>
                              <OtpPill t={t()} />
                            </Show>
                            <span class={`text-xs tabular-nums group-hover:opacity-0 ${t().unread ? "font-bold text-text" : "text-faint"}`}>
                              {listDate(t().internalDate)}
                            </span>
                          </span>
                        </div>
                        <div class="flex min-w-0 items-center gap-1.5 text-xs">
                          <span class={`truncate ${t().unread ? "font-semibold text-text" : "text-text"}`}>
                            {t().subject || "(no subject)"}
                          </span>
                          <Show when={t().snippet}>
                            <span class="min-w-0 flex-1 truncate text-faint">— {t().snippet}</span>
                          </Show>
                        </div>
                      </div>
                    </Show>

                    <HoverTray t={t()} />
                  </div>
                </Show>
              );
            }}
          </For>
        </div>
      </Show>
      <Show when={contextMenu()}>
        {(menu) => (
          <ThreadContextMenu
            x={menu().x}
            y={menu().y}
            thread={menu().thread}
            inInbox={p.inInbox ?? true}
            actions={p.actions}
            onClose={() => setContextMenu(null)}
            onCopyCode={p.onCopyCode}
          />
        )}
      </Show>
    </div>
  );
}
