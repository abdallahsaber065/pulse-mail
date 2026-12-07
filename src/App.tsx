import { batch, createEffect, createMemo, createResource, createSignal, ErrorBoundary, lazy, on, onCleanup, onMount, Show, Suspense } from "solid-js";
import TopBar from "./components/TopBar";
import Sidebar from "./components/Sidebar";
import ThreadList from "./components/ThreadList";
import SelectionToolbar from "./components/SelectionToolbar";
import { loadRows } from "./lib/paging";
import Reader from "./components/Reader";
import { InboxTabs, CATEGORY_TABS } from "./components/InboxTabs";
import Onboarding from "./components/Onboarding";
import ShortcutsHelp from "./components/ShortcutsHelp";
import CommandPalette from "./components/CommandPalette";
import LabelPicker from "./components/LabelPicker";
import { emptyDraft, parseMailto } from "./lib/compose";
import { buildPaletteCommands } from "./lib/build-palette";
import { createComposeController } from "./lib/use-compose";
import { createSelectionController, type SelectionOverride } from "./lib/use-selection";
import { createThreadActions, type ThreadActionRef } from "./lib/use-thread-actions";
import SettingsPanel from "./components/SettingsPanel";
import UpdateDialog from "./components/UpdateDialog";
import { TopProgress } from "./components/SyncIndicator";
import { snack, SnackbarHost } from "./components/Snackbar";
import { confirmDialog, DialogHost } from "./components/ui/dialog";
import type { IconName } from "./components/Icon";
import { api, isDemo, onEvent } from "./lib/api";
import { DEMO, DEMO_COMPOSE } from "./lib/mock";
import DemoToast from "./components/DemoToast";
import { labelName } from "./lib/format";
import { checkLink } from "./lib/links";
import { accountColor, combineSync, windowLabel } from "./lib/accounts";
import { installShortcuts } from "./lib/shortcuts";
import { effectivePane, prefs as uiPrefs } from "./lib/prefs";
import { theme } from "./lib/theme";
import { mergeResults, needsServer, searchReady, serverSearchable } from "./lib/search";
import type {
  Account,
  ActionFailure,
  Activity,
  Attachment,
  Category,
  Message,
  NotificationMode,
  OpenTarget,
  PrefKey,
  Prefs,
  SyncStatus,
  SyncWindow,
  ThreadRow,
  UpdateState,
} from "./lib/types";

type ThreadRef = ThreadActionRef;

const VIEW_KEY = "pm.accountView";
// Keep TipTap/ProseMirror out of the inbox startup path.
const Compose = lazy(() => import("./components/Compose"));

function demoLabel(params: URLSearchParams | null): string {
  const v = params?.get("label");
  if (!v) return "INBOX";
  if (/^clients$/i.test(v)) return "Label_1";
  if (/^receipts$/i.test(v)) return "Label_2";
  return v;
}

export default function App() {
  const [status, { refetch: refetchStatus }] = createResource(api.status);
  /** Live sync status per account (from sync-status events). */
  const [syncs, setSyncs] = createSignal<Record<number, SyncStatus>>({});
  /** Account in view; null = all inboxes. */
  const [accountView, setAccountView] = createSignal<number | null>(
    (() => {
      const v = Number(localStorage.getItem(VIEW_KEY));
      return Number.isFinite(v) && v > 0 ? v : null;
    })(),
  );
  /** Account of the open thread. */
  const [selectedAccount, setSelectedAccount] = createSignal<number | null>(null);
  const [onboarding, setOnboarding] = createSignal<{ mode: "first" | "add"; resume?: { accountId: number; email: string } } | null>(null);
  const [activity, setActivity] = createSignal<Activity[]>([]);
  const [online, setOnline] = createSignal(navigator.onLine);
  const urlParams = typeof window !== "undefined" ? new URLSearchParams(window.location.search) : null;
  const shotMode = urlParams?.has("shot") === true;
  const [label, setLabel] = createSignal(demoLabel(urlParams));
  const [query, setQuery] = createSignal(urlParams?.get("q") ?? "");
  const [debounced, setDebounced] = createSignal(urlParams?.get("q") ?? "");
  /** The query actually searched: blank until it has 2+ characters (a single
   * CJK/Arabic character counts), so the first keystroke never triggers the
   * heaviest FTS scan for the least information. */
  const searchQ = createMemo(() => (searchReady(debounced()) ? debounced().trim() : ""));
  const [demoToast, setDemoToast] = createSignal(false);
  const [selected, setSelected] = createSignal<string | null>(urlParams?.get("thread") ?? null);
  const [cursor, setCursor] = createSignal(0);
  const [collapsed, setCollapsed] = createSignal(false);
  const [help, setHelp] = createSignal(false);
  const [settings, setSettings] = createSignal(false);
  const [palette, setPalette] = createSignal(false);
  const [updateState, setUpdateState] = createSignal<UpdateState | null>(null);
  const [updateModalOpen, setUpdateModalOpen] = createSignal(false);
  const [tick, setTick] = createSignal(0); // bump to reload after "mail-updated"
  const [overrides, setOverrides] = createSignal<Record<string, SelectionOverride>>({});
  const [msgs, setMsgs] = createSignal<Message[]>([]);
  const [msgLoading, setMsgLoading] = createSignal(false);
  /** Which thread `msgs` belongs to; the reader must never show another thread's mail. */
  const [msgsThread, setMsgsThread] = createSignal<string | null>(null);
  /** The last few opened threads, so revisits render instantly instead of flashing skeletons. */
  const threadCache = new Map<string, Message[]>();
  const rememberThread = (id: string, list: Message[]) => {
    threadCache.delete(id);
    threadCache.set(id, list);
    if (threadCache.size > 8) threadCache.delete(threadCache.keys().next().value!);
  };
  /** Body download for the open thread failed (offline, Gmail error). */
  const [bodyError, setBodyError] = createSignal<string | null>(null);
  let searchInput: HTMLInputElement | undefined;

  /** Accounts with their live status merged in. */
  const accounts = createMemo<Account[]>(() => {
    const live = syncs();
    return (status()?.accounts ?? []).map((a) => {
      const sync = live[a.id] ?? a.sync;
      const h = sync.history;
      return {
        ...a,
        sync,
        backfillState: h?.state ?? a.backfillState,
        syncWindow: h?.window ?? a.syncWindow,
      };
    });
  });
  const accountColors = createMemo<Record<number, string> | undefined>(() => {
    if (accounts().length <= 1 || accountView() != null) return undefined;
    return Object.fromEntries(accounts().map((a) => [a.id, accountColor(a)]));
  });
  const sync = createMemo(() => combineSync(accounts().map((a) => a.sync)));
  const signedIn = createMemo(() => (status()?.accounts.length ?? 0) > 0);
  // Forget a view of an account that was removed.
  createEffect(() => {
    const v = accountView();
    const s = status();
    if (v != null && s && !s.accounts.some((a) => a.id === v)) setAccountView(null);
  });
  createEffect(() => {
    const v = accountView();
    if (v == null) localStorage.removeItem(VIEW_KEY);
    else localStorage.setItem(VIEW_KEY, String(v));
  });
  const inInbox = () => label() === "INBOX" && !searchQ();
  const inUserLabel = () => label().startsWith("Label_") && !searchQ();
  // Gmail inbox tabs: on when the viewed account (or any, in All inboxes) wants them.
  const [category, setCategory] = createSignal<Category | null>(null);
  const tabsOn = createMemo(() => {
    if (!inInbox()) return false;
    const v = accountView();
    const list = status()?.accounts ?? [];
    return list.some((a) => (v == null || a.id === v) && a.categoryTabs !== false);
  });
  const [categoryCounts, { refetch: refetchCategoryCounts }] = createResource(
    () => (signedIn() && tabsOn() ? `${tick()}|${accountView() ?? ""}` : false),
    () => api.categoryCounts(accountView()),
    { initialValue: [] },
  );

  const [labels, { refetch: refetchLabels }] = createResource(
    () => (signedIn() ? `${tick()}|${accountView() ?? ""}` : false),
    () => api.labels(accountView()),
    { initialValue: [] },
  );
  // Infinite scroll: the list grows a page at a time as you near the end.
  // 50 keeps the first paint of a switch cheap; older pages load on scroll.
  const PAGE = 50;
  const [limit, setLimit] = createSignal(PAGE);
  const pageContexts = new WeakMap<ThreadRow[], string>();
  /** View (label|query|account|category, without tick) a fetched list belongs to. */
  const viewContexts = new WeakMap<ThreadRow[], string>();
  /** Recent results per view, so switching back renders instantly (stale-while-revalidate). */
  const viewCache = new Map<string, ThreadRow[]>();
  const rememberView = (key: string, rows: ThreadRow[]) => {
    viewCache.delete(key);
    viewCache.set(key, rows);
    if (viewCache.size > 8) viewCache.delete(viewCache.keys().next().value!);
  };
  const viewKeyNow = () => `${label()}|${searchQ()}|${accountView() ?? ""}|${tabsOn() && category() ? category()! : ""}`;
  const [threads, { refetch: refetchThreads }] = createResource(
    () =>
      signedIn()
        ? `${label()}|${searchQ()}|${tick()}|${limit()}|${accountView() ?? ""}|${tabsOn() && category() ? category()! : ""}`
        : false,
    async (sourceKey, info) => {
      if (!sourceKey) return [];
      const [lbl, q, tStr, nStr, aStr, cStr] = sourceKey.split("|");
      const n = Number(nStr);
      const a = aStr ? Number(aStr) : null;
      const c = (cStr && cStr !== "null" ? cStr : null) as Category | null;
      const context = `${lbl}|${q}|${tStr}|${aStr}|${cStr}`;
      const previous = info.value && pageContexts.get(info.value) === context && info.value.length < n ? info.value : [];
      const result = await loadRows((offset, count) => q ? api.search(q, count, a, offset) : api.threads(lbl, count, offset, a, c), n, previous);
      pageContexts.set(result, context);
      const vkey = `${lbl}|${q}|${aStr}|${cStr}`;
      viewContexts.set(result, vkey);
      rememberView(vkey, result);
      return result;
    },
    { initialValue: [] as ThreadRow[] },
  );
  // Gmail server search runs a little after the local one (it costs quota
  // and a round trip) and adds what isn't cached; results merge by thread.
  const [serverQ, setServerQ] = createSignal("");
  const [serverRetry, setServerRetry] = createSignal(0);
  createEffect(
    on(debounced, (q) => {
      setServerQ("");
      setServerHits([]);
      setServerState("idle");
      const h = setTimeout(() => setServerQ(serverSearchable(q) ? q.trim() : ""), 450);
      onCleanup(() => clearTimeout(h));
    }),
  );
  const [serverHits, setServerHits] = createSignal<ThreadRow[]>([]);
  const [serverState, setServerState] = createSignal<"idle" | "loading" | "done" | "error">("idle");
  createEffect(
    on([serverQ, accountView, signedIn, serverRetry], ([q, a, ok]) => {
      setServerHits([]);
      if (!q || !ok) return setServerState("idle");
      let live = true;
      onCleanup(() => (live = false));
      setServerState("loading");
      api
        .searchServer(q, 50, a)
        .then((r) => live && batch(() => (setServerHits(r), setServerState("done"))))
        .catch(() => live && setServerState("error"));
    }),
  );
  const searching = () => !!searchQ();
  const loadMore = () => {
    if (!threads.loading && threads().length >= limit() && threads().length > 0) setLimit((n) => n + PAGE);
  };

  const rows = createMemo(() => {
    const o = overrides();
    // While the fetch for the new view is in flight the resource still holds
    // the previous view's rows; showing those under the new tab is a glitch.
    // Show the new view's own cached rows instead (stale-while-revalidate),
    // or nothing (skeleton) on a first visit.
    const key = viewKeyNow();
    const list = viewContexts.get(threads()) === key ? threads() : viewCache.get(key) ?? [];
    const base = searching() ? mergeResults(list, serverHits()) : list;
    const q = searchQ().toLowerCase();
    const unreadOnly = label() === "UNREAD" || q.includes("is:unread");
    const starredOnly = label() === "STARRED" || q.includes("is:starred");
    const curLabel = label();
    const curCat = tabsOn() ? category() : null;

    return base
      .filter((t) => {
        const x = o[t.threadId];
        if (x) {
          if (x.removed) return false;
          if (x.removedFromLabel && x.removedFromLabel === curLabel) return false;
          if (x.removedFromCategory && x.removedFromCategory === curCat) return false;
          const isUnread = x.unread ?? t.unread;
          if (unreadOnly && !isUnread) return false;
          const isStarred = x.starred ?? t.starred;
          if (starredOnly && !isStarred) return false;
          const isImportant = x.important ?? t.important;
          if ((curLabel === "IMPORTANT" || q.includes("is:important")) && !isImportant) return false;
        } else {
          if (unreadOnly && !t.unread) return false;
          if (starredOnly && !t.starred) return false;
          if ((curLabel === "IMPORTANT" || q.includes("is:important")) && !t.important) return false;
        }
        return true;
      })
      .map((t) => {
        const x = o[t.threadId];
        return x
          ? {
              ...t,
              unread: x.unread ?? t.unread,
              starred: x.starred ?? t.starred,
              important: x.important ?? t.important,
            }
          : t;
      });
  });
  // Overrides whose server call finished are dropped on the next reload.
  const settled = new Set<string>();
  const {
    selection,
    selectingAll,
    bulkBusy,
    bulkProgress,
    selectionCount,
    selectionScope,
    selectionReady,
    checked,
    checkThread,
    checkAll,
    clearSelection,
    markSelected,
    bulkArchive,
    bulkStar,
    bulkTrash,
    stopBulkAction,
  } = createSelectionController({
    rows,
    selected,
    setSelected,
    accountView,
    label,
    labels,
    inUserLabel,
    tabsOn,
    category,
    query,
    debounced,
    searchQ,
    searching,
    threadsLoading: () => threads.loading,
    serverState,
    setOverrides,
    settled,
    bumpTick: () => setTick((n) => n + 1),
    refetchLabels: () => void refetchLabels(),
    refetchStatus: () => void refetchStatus(),
  });

  const messages = createMemo(() => {
    // Nothing foreign can ever reach the reader, even mid-flight.
    if (msgsThread() !== selected()) return [];
    const x = selected() ? overrides()[selected()!] : undefined;
    return x
      ? msgs().map((m) => {
          let labelIds = m.labelIds;
          if (x.category) {
            const others = new Set(CATEGORY_TABS.map((c) => c.id));
            labelIds = [...labelIds.filter((l) => !others.has(l as Category)), x.category];
          }
          if (x.important !== undefined) {
            labelIds = x.important
              ? (labelIds.includes("IMPORTANT") ? labelIds : [...labelIds, "IMPORTANT"])
              : labelIds.filter((l) => l !== "IMPORTANT");
          }
          if (x.addedLabels?.length) {
            for (const al of x.addedLabels) if (!labelIds.includes(al)) labelIds = [...labelIds, al];
          }
          if (x.removedLabels?.length) {
            const rem = new Set(x.removedLabels);
            labelIds = labelIds.filter((l) => !rem.has(l));
          }
          return {
            ...m,
            unread: x.unread ?? m.unread,
            starred: x.starred ?? m.starred,
            labelIds,
          };
        })
      : msgs();
  });

  createEffect(
    on(threads, () => {
      if (settled.size === 0) return;
      setOverrides((o) => {
        const n = { ...o };
        settled.forEach((id) => delete n[id]);
        return n;
      });
      settled.clear();
    }),
  );

  // Debounce search typing.
  createEffect(
    on(query, (q) => {
      const h = setTimeout(() => setDebounced(q), 150);
      onCleanup(() => clearTimeout(h));
    }),
  );
  createEffect(
    on(
      [label, debounced, accountView, category],
      () => {
        setCursor(0);
        setLimit(PAGE);
      },
      { defer: true },
    ),
  );
  createEffect(() => {
    const s = status();
    if (s) setSyncs(Object.fromEntries(s.accounts.map((a) => [a.id, a.sync])));
  });
  // First run: no account yet. Also resume an account whose setup was
  // interrupted (signed in, but the download range was never chosen).
  let resumeChecked = false;
  createEffect(() => {
    const s = status();
    if (!s || onboarding()) return;
    if (s.accounts.length === 0) {
      setOnboarding({ mode: "first" });
      return;
    }
    if (!resumeChecked) {
      resumeChecked = true;
      const pending = s.accounts.find((a) => a.backfillState === "setup");
      if (pending) setOnboarding({ mode: "add", resume: { accountId: pending.id, email: pending.email } });
    }
  });
  createEffect(
    on(signedIn, (yes) => {
      if (yes) void api.activity().then(setActivity, () => {});
    }),
  );

  // Reader: show what is cached immediately, then fetch missing bodies.
  let loadSeq = 0;
  const loadThread = async (id: string, fetchBodies: boolean) => {
    const seq = ++loadSeq;
    const acct = selectedAccount();
    const cached = await api.thread(id, acct).catch(() => [] as Message[]);
    if (seq !== loadSeq) return;
    if (cached.length) {
      setMsgs((prev) => {
        if (
          prev.length === cached.length &&
          prev.every((p, idx) => p.id === cached[idx].id && p.bodyLoaded === cached[idx].bodyLoaded)
        ) {
          let changed = false;
          const merged = prev.map((p, idx) => {
            const c = cached[idx];
            if (
              p.unread !== c.unread ||
              p.starred !== c.starred ||
              p.labelIds.length !== c.labelIds.length ||
              p.labelIds.some((l, i) => l !== c.labelIds[i])
            ) {
              changed = true;
              return { ...p, unread: c.unread, starred: c.starred, labelIds: c.labelIds };
            }
            return p;
          });
          return changed ? merged : prev;
        }
        return cached;
      });
      setMsgsThread(id);
      rememberThread(id, msgs());
    }
    if (fetchBodies && (cached.length === 0 || cached.some((m) => !m.bodyLoaded))) {
      setBodyError(null);
      try {
        const full = await api.loadThread(id, acct);
        if (seq === loadSeq) {
          setMsgs(full);
          setMsgsThread(id);
          rememberThread(id, full);
        }
      } catch (e) {
        if (seq === loadSeq) setBodyError((e as Error).message);
      }
    }
    if (seq === loadSeq) setMsgLoading(false);
  };
  createEffect(
    on(selected, (id) => {
      setBodyError(null);
      if (id) {
        // Show this thread instantly if we have it cached; otherwise show the
        // skeleton — never the previous thread's messages under a new header.
        const hit = threadCache.get(id);
        if (hit) {
          setMsgsThread(id);
          setMsgs(hit);
        } else {
          setMsgsThread(id);
          setMsgs([]);
        }
        setMsgLoading(true);
        void loadThread(id, true);
      } else {
        setMsgsThread(null);
        setMsgs([]);
      }
    }),
  );
  createEffect(
    on(
      tick,
      () => {
        const id = selected();
        if (id) void loadThread(id, false);
      },
      { defer: true },
    ),
  );

  // Backend prefs, mirrored for instant (optimistic) updates.
  const [prefs, setPrefs] = createSignal<Prefs | null>(null);
  createEffect(() => {
    const s = status();
    if (s) setPrefs(s.prefs);
  });
  const setPref = async <K extends PrefKey>(key: K, value: Prefs[K]) => {
    // For email_dark, await backend commit first so render_message doesn't race against uncommitted SQLite state.
    if (key === "email_dark") {
      try {
        await api.setPref(key, value);
        setPrefs((p) => (p ? { ...p, [key]: value } : p));
      } catch (e) {
        snack((e as Error).message);
      }
      return;
    }
    const prev = prefs();
    if (prev) setPrefs({ ...prev, [key]: value });
    try {
      await api.setPref(key, value);
    } catch (e) {
      setPrefs(prev);
      snack((e as Error).message);
    }
  };

  /** Link clicked inside an email: phishing check, then the system browser. */
  // ---- Compose: one docked window at a time; drafts autosave to Gmail.
  const {
    compose,
    setCompose,
    openCompose,
    newMessage,
    answer,
    editDraftMessage,
    sendDraft,
    closeCompose,
    discardCompose,
    quickSend,
    handleSendResult,
  } = createComposeController({
    accounts,
    accountView,
    selectedAccount,
  });

  const openLink = async (href: string, text: string) => {
    const mail = parseMailto(href);
    if (mail) {
      newMessage(mail);
      return;
    }
    const c = checkLink(href, text);
    if (!c) {
      snack("That link can't be opened.");
      return;
    }
    if (c.mismatch || c.punycode) {
      const ok = await confirmDialog({
        title: "Check this link",
        icon: "shield",
        body: (
          <div class="space-y-2">
            <Show when={c.mismatch}>
              <p>
                The link says <b class="selectable">{c.shown}</b> but opens <b class="selectable">{c.host}</b>.
              </p>
            </Show>
            <Show when={c.punycode}>
              <p>
                The address <b class="selectable">{c.host}</b> uses look-alike characters.
              </p>
            </Show>
            <p class="text-xs">Phishing emails often disguise links like this. Only continue if you trust the sender.</p>
          </div>
        ),
        confirmLabel: "Open anyway",
        danger: true,
      });
      if (!ok) return;
    }
    void api.openExternal(href).catch((e: Error) => snack(e.message));
  };

  const attachment = async (m: Message, a: Attachment, open: boolean) => {
    snack(open ? `Opening ${a.filename}…` : `Saving ${a.filename}…`);
    try {
      const r = await api.saveAttachment(m.id, a.part, open, selectedAccount());
      if (r.blocked) snack(`${a.filename} can run programs, so it was saved but not opened.`, { duration: 7000 });
      else if (!r.opened) snack(`Saved to Downloads`);
    } catch (e) {
      snack((e as Error).message);
    }
  };

  /** Quietly warm local thread cache + Rust RenderCache on hover/cursor focus. */
  const prefetched = new Set<string>();
  const prefetchThread = (t: ThreadRow | undefined) => {
    if (!t || !signedIn()) return;
    const key = `${t.accountId}:${t.threadId}`;
    if (prefetched.has(key) && threadCache.has(t.threadId)) return;
    prefetched.add(key);
    if (prefetched.size > 32) prefetched.delete(prefetched.values().next().value!);
    void api
      .thread(t.threadId, t.accountId)
      .then((list) => {
        if (!list.length) return;
        if (!threadCache.has(t.threadId)) rememberThread(t.threadId, list);
        const latest = list[list.length - 1];
        if (latest?.bodyLoaded) {
          void api.renderMessage(latest.id, theme.isDark(), false, t.accountId).catch(() => {});
        }
      })
      .catch(() => {
        prefetched.delete(key);
      });
  };

  /** Split-pane triage auto-advance: move smoothly to the next/previous row on Archive/Trash/Spam/Restore. */
  const advanceAfterRemove = (threadId: string) => {
    if (layout() === "full") {
      setSelected(null);
      return;
    }
    const list = rows();
    const idx = list.findIndex((r) => r.threadId === threadId);
    const next = idx >= 0 ? (list[idx + 1] ?? list[idx - 1] ?? null) : null;
    if (!next) {
      setSelected(null);
      return;
    }
    const nextIdx = idx >= 0 && list[idx + 1] ? idx : Math.max(0, idx - 1);
    setCursor(nextIdx);
    batch(() => {
      setSelectedAccount(next.accountId);
      setSelected(next.threadId);
    });
    if (next.unread) setRead(next, true, true);
  };

  // ---- Thread actions (optimistic, with rollback) ----
  const {
    activeUserLabelName,
    archive,
    restoreToInbox,
    notSpam,
    trash,
    markSpam,
    toggleImportant,
    setRead,
    toggleStar,
    moveToTab,
    labelModal,
    setLabelModal,
    openLabelPicker,
    toggleThreadLabel,
    createAndRefreshLabel,
    actions,
  } = createThreadActions({
    selected,
    setSelected,
    advanceAfterRemove,
    accountView,
    label,
    labels,
    inInbox,
    inUserLabel,
    category,
    msgsThread,
    messages,
    overrides,
    setOverrides,
    settled,
    refetchLabels: () => void refetchLabels(),
  });

  /** Copy a verification code and, when `otp_mark_read` is enabled, mark the
   * unread verification thread as read immediately with a one-click Undo. */
  const copyCode = async (code: string, target?: ThreadRef | null, msg?: Message | null) => {
    try {
      await api.copyText(code, true);
    } catch {
      snack("Couldn't copy the code");
      return;
    }
    // Positive sender feedback when copying directly from the list/context menu.
    if (!msg && target && "fromEmail" in target && typeof (target as ThreadRow).fromEmail === "string" && target.accountId != null) {
      void api.otpFeedback(target.accountId, (target as ThreadRow).fromEmail, true, null).catch(() => {});
    }
    const markReadPref = (prefs()?.otp_mark_read ?? "1") !== "0";
    const resolvedTarget: ThreadRef | null =
      target ??
      (msg
        ? {
            threadId: msg.threadId,
            accountId: selectedAccount(),
            unread: msg.unread,
            starred: msg.starred,
            important: msg.labelIds.includes("IMPORTANT"),
          }
        : null);
    if (markReadPref && resolvedTarget?.unread) {
      setRead(resolvedTarget, true, true);
      snack(`Code ${code} copied · marked as read`, {
        action: { label: "Undo", run: () => setRead(resolvedTarget, false, true) },
      });
    } else {
      snack(`Code ${code} copied to clipboard`);
    }
  };

  const openSignInLink = (href: string, msg: Message) => {
    void openLink(href, "Sign-in link");
    if ((prefs()?.otp_mark_read ?? "1") !== "0") {
      const t = current() ?? {
        threadId: msg.threadId,
        accountId: selectedAccount(),
        unread: msg.unread,
        starred: msg.starred,
        important: msg.labelIds.includes("IMPORTANT"),
      };
      if (t.unread) setRead(t, true, true);
    }
  };

  /** The open thread, else the row under the keyboard cursor. */
  const current = (): ThreadRef | undefined => {
    const id = selected();
    if (!id) return rows()[cursor()];
    const row = rows().find((r) => r.threadId === id && r.accountId === (selectedAccount() ?? r.accountId));
    if (row) return row;
    const m = messages();
    return m.length
      ? {
          threadId: id,
          accountId: selectedAccount(),
          unread: m.some((x) => x.unread),
          starred: m.some((x) => x.starred),
          important: m.some((x) => x.labelIds.includes("IMPORTANT")),
        }
      : undefined;
  };

  const openThread = async (t: ThreadRow, index: number) => {
    setCursor(index);
    if (label() === "DRAFT") {
      try {
        const cached = await api.thread(t.threadId, t.accountId);
        const draftMsg = cached.find((m) => m.labelIds.includes("DRAFT") || m.id.startsWith("draft_")) ?? cached[cached.length - 1];
        if (draftMsg) {
          editDraftMessage(draftMsg, t.accountId);
          return;
        }
      } catch {
        // Fallback to opening thread
      }
    }
    batch(() => {
      setSelectedAccount(t.accountId);
      setSelected(t.threadId);
    });
    if (t.unread) setRead(t, true, true);
  };

  /** Opening a thread from a toast click or deep link marks it read, like a
   * row click. The row may not be in the loaded list (another view, old
   * mail), so fall back to a direct idempotent modify + refresh. */
  const markOpenedRead = (threadId: string, accountId: number | null) => {
    const row = rows().find((r) => r.threadId === threadId && (accountId == null || r.accountId === accountId));
    if (row?.unread) {
      setRead(row, true, true);
      return;
    }
    void api
      .modifyThread(threadId, [], ["UNREAD"], accountId)
      .then(() => {
        settled.add(threadId);
        setTick((n) => n + 1);
      })
      .catch(() => {});
  };

  const openTarget = (t: OpenTarget | null) => {
    if (!t) return;
    batch(() => {
      setQuery("");
      setLabel("INBOX");
      const v = accountView();
      if (v != null && v !== t.accountId) setAccountView(t.accountId);
      setSelectedAccount(t.accountId);
      setSelected(t.threadId);
    });
    markOpenedRead(t.threadId, t.accountId);
  };

  const goto = (id: string) =>
    batch(() => {
      setQuery("");
      setSelected(null);
      setLabel(id);
      if (id === "INBOX") setCategory(null);
    });

  const applyUpdateState = (next: UpdateState) => {
    const prev = updateState();
    setUpdateState(next);
    if (!next.version) return;
    const isDismissed = next.dismissedVersion === next.version;
    if (next.phase === "available" && prev?.phase !== "available" && !isDismissed && !updateModalOpen()) {
      snack(`Pulse Mail v${next.version} is available`, {
        duration: 8000,
        action: { label: "View", run: () => setUpdateModalOpen(true) },
      });
    } else if (next.phase === "ready" && prev?.phase !== "ready" && !updateModalOpen()) {
      snack(`Pulse Mail v${next.version} is ready to install`, {
        duration: 15000,
        action: { label: "Restart & install", run: () => void installUpdate() },
      });
    }
  };

  const checkUpdates = async (openModal = false) => {
    if (openModal) setUpdateModalOpen(true);
    try {
      const snap = await api.updateCheck();
      applyUpdateState(snap);
      if (snap.phase === "upToDate") {
        snack(`You're on the latest version (v${snap.currentVersion}).`);
      }
    } catch (e) {
      snack((e as Error).message);
    }
  };

  const downloadUpdate = async () => {
    try {
      const snap = await api.updateDownload();
      applyUpdateState(snap);
    } catch (e) {
      snack((e as Error).message);
    }
  };

  const installUpdate = async () => {
    try {
      await api.updateInstall();
      if (isDemo) {
        await refetchStatus();
        setUpdateModalOpen(false);
        const s = await api.updateStatus();
        setUpdateState(s);
        snack(`Updated to Pulse Mail v${s.currentVersion} (demo)`);
      }
    } catch (e) {
      snack((e as Error).message);
    }
  };

  const dismissUpdate = async () => {
    const ver = updateState()?.version;
    if (!ver) return;
    try {
      const snap = await api.updateDismiss(ver);
      setUpdateState(snap);
    } catch {
      // Ignore dismiss failure
    }
  };

  onMount(() => {
    if (!isDemo || !urlParams?.has("toast")) return;
    const t = window.setTimeout(() => setDemoToast(true), 700);
    onCleanup(() => window.clearTimeout(t));
  });

  onMount(() => {
    // Freeze CSS animations & webview work while the window is minimized or hidden to tray (see body.win-hidden).
    const setHidden = (hidden: boolean) => {
      document.body.classList.toggle("win-hidden", hidden);
    };
    const syncHidden = () => setHidden(document.hidden);
    syncHidden();
    document.addEventListener("visibilitychange", syncHidden);
    const onFocus = () => setHidden(false);
    window.addEventListener("focus", onFocus);
    onCleanup(() => {
      document.removeEventListener("visibilitychange", syncHidden);
      window.removeEventListener("focus", onFocus);
    });
    const initThread = urlParams?.get("thread");
    if (initThread) {
      setSelectedAccount(1);
      setSelected(initThread);
      void loadThread(initThread, true);
      markOpenedRead(initThread, 1);
    }
    if (isDemo && urlParams?.has("compose")) {
      openCompose(
        { ...emptyDraft(), ...DEMO_COMPOSE, attachments: [...DEMO_COMPOSE.attachments] },
        "New message",
        1,
        true,
        urlParams.get("compose") === "max",
      );
    }
    if (isDemo && urlParams?.has("settings")) {
      setSettings(true);
    }
    const idlePreload = window.requestIdleCallback?.(() => void import("./components/Compose")) ?? window.setTimeout(() => void import("./components/Compose"), 800);
    onCleanup(() => {
      if (typeof window.cancelIdleCallback === "function" && typeof idlePreload === "number") {
        window.cancelIdleCallback(idlePreload);
      } else {
        window.clearTimeout(idlePreload);
      }
    });
    // Hydrate current updater state (keeps update pill & dialog accurate when reopening from tray).
    void api.updateStatus().then((s) => setUpdateState(s), () => {});
    // Register cleanups synchronously (inside the owner), then do async work.
    let disposed = false;
    let unlisteners: (() => void)[] = [];
    let mailTimer: ReturnType<typeof setTimeout> | undefined;
    let countsTimer: ReturnType<typeof setTimeout> | undefined;
    void Promise.all([
      onEvent<null>("mail-updated", () => {
        clearTimeout(mailTimer);
        mailTimer = setTimeout(() => setTick((n) => n + 1), 350);
      }),
      // Local label/read changes only refresh counts + list without reloading the open Reader.
      onEvent<null>("counts-updated", () => {
        clearTimeout(countsTimer);
        countsTimer = setTimeout(() => {
          void refetchLabels();
          if (tabsOn()) void refetchCategoryCounts();
          void refetchThreads();
        }, 250);
      }),
      onEvent<ActionFailure>("action-failed", (fail) => {
        if (fail.threadIds.length) {
          setOverrides((o) => {
            const n = { ...o };
            for (const id of fail.threadIds) delete n[id];
            return n;
          });
        }
        snack(fail.message || "Couldn't save that change to Gmail. Reverted.", { duration: 6000 });
        setTick((n) => n + 1);
      }),
      onEvent<boolean>("window-visibility", (vis) => setHidden(!vis)),
      onEvent<null>("accounts-changed", () => void refetchStatus()),
      onEvent<SyncStatus>("sync-status", (s) => {
        setSyncs((m) => ({ ...m, [s.accountId]: s }));
        // A status for an account we don't know yet (just added): reload.
        if (status() && !status()!.accounts.some((a) => a.id === s.accountId)) void refetchStatus();
      }),
      onEvent<import("./lib/types").SendResult>("send-result", handleSendResult),
      onEvent<Activity>("sync-activity", (a) => setActivity((xs) => [...xs.slice(-59), a])),
      onEvent<OpenTarget>("open-thread", (t) => {
        void api.takePendingOpen();
        openTarget(t);
      }),
      onEvent<UpdateState>("update-state", (u) => applyUpdateState(u)),
      onEvent<null>("open-update", () => {
        setUpdateModalOpen(true);
        const cur = updateState();
        if (!cur || cur.phase === "idle" || cur.phase === "upToDate" || cur.phase === "error") {
          void checkUpdates(true);
        }
      }),
    ]).then((u) => {
      if (disposed) u.forEach((f) => f());
      else unlisteners = u;
    });
    const goOnline = () => {
      setOnline(true);
      void api.syncNow(false);
    };
    const goOffline = () => setOnline(false);
    window.addEventListener("online", goOnline);
    window.addEventListener("offline", goOffline);
    let stepTimer: ReturnType<typeof setTimeout> | undefined;
    onCleanup(() => {
      disposed = true;
      clearTimeout(mailTimer);
      clearTimeout(countsTimer);
      clearTimeout(stepTimer);
      unlisteners.forEach((u) => u());
      window.removeEventListener("online", goOnline);
      window.removeEventListener("offline", goOffline);
    });
    void api.takePendingOpen().catch(() => null).then(openTarget);

    const step = (d: number) => {
      const list = rows();
      if (list.length === 0) return;
      const i = Math.min(Math.max(cursor() + d, 0), list.length - 1);
      setCursor(i);
      const target = list[i];
      if (!target) return;
      prefetchThread(target);
      if (selected() && target.threadId !== selected()) {
        clearTimeout(stepTimer);
        if (layout() === "full") {
          void openThread(target, i);
        } else {
          // Smoothly open focused row in split-pane after a brief debounce so rapid j/k never janks the reader.
          stepTimer = setTimeout(() => {
            if (cursor() === i && selected() && rows()[i]?.threadId === target.threadId) {
              void openThread(target, i);
            }
          }, 70);
        }
      }
    };
    const withCurrent = (f: (t: ThreadRef) => void) => () => {
      const t = current();
      if (t) f(t);
    };
    const remove = installShortcuts({
      // In split or full-page reading, j/k smoothly move to the next/previous conversation.
      next: () => step(1),
      prev: () => step(-1),
      open: () => {
        const t = rows()[cursor()];
        if (t) openThread(t, cursor());
      },
      back: () => setSelected(null),
      focusSearch: () => searchInput?.focus(),
      goto,
      copyCode: () => {
        const otpMessage = [...messages()].reverse().find((m) => m.otpCode);
        if (otpMessage?.otpCode) {
          void copyCode(otpMessage.otpCode, current(), otpMessage);
          return;
        }
        const focusedRow = rows()[cursor()];
        if (focusedRow?.otpCode) void copyCode(focusedRow.otpCode, focusedRow);
      },
      compose: () => newMessage(),
      reply: (mode) => {
        const last = messages()[messages().length - 1];
        if (selected() && last) void answer(last, mode);
      },
      refresh: () => void api.syncNow(),
      toggleHelp: () => setHelp((h) => !h),
      archive: withCurrent((t) => (inInbox() || inUserLabel() ? archive(t) : snack("Archive works from the Inbox or a label"))),
      trash: withCurrent(trash),
      markSpam: withCurrent(markSpam),
      star: withCurrent(toggleStar),
      labelPicker: withCurrent((t) => void openLabelPicker(t)),
      switchAccount: (n) => {
        const list = accounts();
        if (list.length === 0) return;
        if (n === 0) {
          batch(() => {
            setAccountView(null);
            setSelected(null);
          });
          snack("Showing all inboxes");
          return;
        }
        const acct = list[n - 1];
        if (acct) {
          batch(() => {
            setAccountView(acct.id);
            setSelected(null);
          });
          snack(`Switched to ${acct.displayName || acct.email}`);
        }
      },
      markRead: () => selectionCount() ? void markSelected(true) : withCurrent((t) => setRead(t, true))(),
      markUnread: () => selectionCount() ? void markSelected(false) : withCurrent((t) => setRead(t, false))(),
      settings: () => setSettings(true),
    });
    onCleanup(remove);
    // Ctrl+K opens the palette from anywhere, even while typing.
    const onPaletteKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "k") {
        // In the compose editor Ctrl+K inserts a link.
        if (e.target instanceof Element && e.target.closest(".ProseMirror")) return;
        e.preventDefault();
        if (!onboarding()) setPalette((v) => !v);
      }
    };
    window.addEventListener("keydown", onPaletteKey);
    // Files dropped outside the compose drop zone must never navigate the
    // webview to the file.
    const noDrop = (e: DragEvent) => {
      if (!(e.target instanceof Element && e.target.closest("[data-dropzone]"))) e.preventDefault();
    };
    window.addEventListener("dragover", noDrop);
    window.addEventListener("drop", noDrop);
    onCleanup(() => (window.removeEventListener("dragover", noDrop), window.removeEventListener("drop", noDrop)));
    onCleanup(() => window.removeEventListener("keydown", onPaletteKey));
  });

  const removeAccount = async (accountId: number) => {
    const account = accounts().find((a) => a.id === accountId)?.email ?? "This account";
    const only = accounts().length === 1;
    const ok = await confirmDialog({
      icon: "logout",
      title: only ? "Sign out of Pulse Mail?" : "Remove this account?",
      body: (
        <>
          <span class="font-medium text-text">{account}</span> will be signed out on this PC and the mail cached here for it will be
          removed. Your Gmail account isn't affected, and you can add it back anytime.
        </>
      ),
      confirmLabel: only ? "Sign out" : "Remove",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.signOut(accountId);
      snack(only ? "Signed out" : `Removed ${account}`);
    } catch (e) {
      snack((e as Error).message);
    }
    batch(() => {
      if (selectedAccount() === accountId) setSelected(null);
      if (accountView() === accountId) setAccountView(null);
      setSyncs((m) => {
        const n = { ...m };
        delete n[accountId];
        return n;
      });
    });
    if (only) setActivity([]);
    await refetchStatus();
    setTick((n) => n + 1);
  };

  const pauseHistory = async (accountId: number, pause: boolean) => {
    try {
      if (pause) await api.pauseHistory(accountId);
      else await api.resumeHistory(accountId);
    } catch (e) {
      snack((e as Error).message);
    }
  };

  const setSyncWindow = async (accountId: number, w: SyncWindow) => {
    try {
      await api.setSyncWindow(accountId, w);
      snack(`Downloading ${windowLabel(w).toLowerCase()} for this account`);
    } catch (e) {
      snack((e as Error).message);
    }
    await refetchStatus();
  };

  const updateSetting = async (f: () => Promise<unknown>) => {
    try {
      await f();
    } catch (e) {
      snack((e as Error).message);
    }
    await refetchStatus();
  };

  const empty = (): { icon: IconName; title: string; hint: string } => {
    const q = searchQ();
    if (q)
      return {
        icon: "searchOff",
        title: `No results for "${q}"`,
        hint:
          serverState() === "loading"
            ? isDemo ? "Searching the demo mailbox…" : "Searching all of Gmail…"
            : serverState() === "error"
              ? `Couldn't reach ${isDemo ? "the demo mailbox" : "Gmail"}, so only mail saved on this PC was searched.`
              : serverState() === "idle"
                ? `Searched the mail saved on this PC. Type at least two characters to also search ${isDemo ? "the demo mailbox" : "Gmail"}.`
                : `Searched ${isDemo ? "the demo mailbox" : "Gmail"} and the mail saved on this PC.`,
      };
    if (label() === "INBOX") return { icon: "doneAll", title: "You're all caught up", hint: "New mail shows up here the moment it arrives." };
    const name = labelName(label(), labels().find((l) => l.id === label())?.name ?? label());
    return { icon: "inboxEmpty", title: `Nothing in ${name}`, hint: "Older mail appears here as the download progresses." };
  };
  // Everything the Ctrl+K palette can do, built fresh when it opens.
  const paletteCommands = () =>
    buildPaletteCommands({
      current,
      selected,
      messages,
      label,
      labels,
      inInbox,
      inUserLabel,
      activeUserLabelName,
      tabsOn,
      category,
      accounts,
      collapsed,
      updateState,
      archive,
      restoreToInbox,
      notSpam,
      openLabelPicker: (t) => void openLabelPicker(t),
      toggleStar,
      setRead,
      copyCode: (c, t) => void copyCode(c, t),
      setSelected,
      setCategory,
      setAccountView,
      moveToTab: (t, c) => void moveToTab(t, c),
      goto,
      setOnboarding,
      newMessage: () => newMessage(),
      answer: (m, mode) => void answer(m, mode),
      syncNow: () => void api.syncNow(),
      focusSearch: () => searchInput?.focus(),
      toggleCollapsed: () => setCollapsed((c) => !c),
      openSettings: () => setSettings(true),
      openHelp: () => setHelp(true),
      checkUpdates: () => void checkUpdates(true),
      downloadUpdate: () => {
        setUpdateModalOpen(true);
        void downloadUpdate();
      },
      installUpdate: () => void installUpdate(),
      openUpdateDialog: () => setUpdateModalOpen(true),
    });

  // Reading pane: right / bottom / full page, falling back to full page
  // when the window is too small for the split.
  const [viewport, setViewport] = createSignal({ w: window.innerWidth, h: window.innerHeight });
  {
    const onResize = () => setViewport({ w: window.innerWidth, h: window.innerHeight });
    window.addEventListener("resize", onResize);
    onCleanup(() => window.removeEventListener("resize", onResize));
  }
  const layout = () => effectivePane(uiPrefs.pane(), viewport().w, viewport().h);
  const [resizing, setResizing] = createSignal(false);

  const startResizeWidth = (e: PointerEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startW = uiPrefs.splitWidth();
    setResizing(true);

    const onMove = (ev: PointerEvent) => {
      const delta = ev.clientX - startX;
      const maxW = Math.max(300, Math.floor(window.innerWidth * 0.65));
      const next = Math.min(Math.max(startW + delta, 260), maxW);
      uiPrefs.setSplitWidth(next);
    };

    const onUp = () => {
      setResizing(false);
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  const startResizeHeight = (e: PointerEvent) => {
    e.preventDefault();
    const startY = e.clientY;
    const startH = uiPrefs.splitHeight();
    setResizing(true);

    const onMove = (ev: PointerEvent) => {
      const delta = ev.clientY - startY;
      const maxH = Math.max(200, Math.floor(window.innerHeight * 0.65));
      const next = Math.min(Math.max(startH + delta, 160), maxH);
      uiPrefs.setSplitHeight(next);
    };

    const onUp = () => {
      setResizing(false);
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  const listClass = () => {
    if (!selected()) return "min-h-0 flex-1";
    switch (layout()) {
      case "right":
        return "shrink-0";
      case "bottom":
        return "shrink-0";
      default:
        return "hidden";
    }
  };

  const listStyle = () => {
    if (!selected()) return {};
    if (layout() === "right") return { width: `${uiPrefs.splitWidth()}px`, "max-width": "65vw" };
    if (layout() === "bottom") return { height: `${uiPrefs.splitHeight()}px`, "max-height": "65vh" };
    return {};
  };

  const listLoading = () =>
    rows().length === 0 &&
    (threads.loading ||
      (searching() && needsServer(searchQ()) && serverState() === "loading") ||
      (!searching() && (!!sync()?.foreground || !!sync()?.progress)));

  return (
    <div class="flex h-full flex-col">
      <TopProgress sync={signedIn() ? sync() : null} online={online()} />
      <TopBar
        query={query()}
        onQuery={setQuery}
        onToggleSidebar={() => setCollapsed((c) => !c)}
        onRefresh={() => void api.syncNow()}
        onHelp={() => setHelp(true)}
        onSettings={() => setSettings(true)}
        onSignOut={(id) => void removeAccount(id)}
        accounts={accounts()}
        currentAccount={accountView()}
        onSelectAccount={(id) =>
          batch(() => {
            setAccountView(id);
            setSelected(null);
          })
        }
        onAddAccount={() => setOnboarding({ mode: "add" })}
        onPauseHistory={(id, pause) => void pauseHistory(id, pause)}
        sync={sync()}
        online={online()}
        activity={activity()}
        searchRef={(el) => (searchInput = el)}
        update={updateState()}
        onOpenUpdate={() => setUpdateModalOpen(true)}
        demo={isDemo && !shotMode}
      />
      <div class="flex min-h-0 flex-1">
        <Sidebar
          labels={labels()}
          categoryCounts={categoryCounts()}
          current={label()}
          category={tabsOn() ? category() : null}
          searching={searching()}
          collapsed={collapsed()}
          onCompose={() => newMessage()}
          onSelect={(id) => {
            goto(id);
            void refetchLabels();
          }}
          onSelectCategory={(c) => {
            batch(() => {
              setQuery("");
              setSelected(null);
              setLabel("INBOX");
              setCategory(c);
            });
            void refetchLabels();
          }}
        />
        <main class={`mb-4 mr-4 flex min-w-0 flex-1 overflow-hidden rounded-2xl bg-surface ${layout() === "bottom" ? "flex-col" : ""} ${resizing() ? "select-none" : ""}`}>
          <Show when={status() && signedIn()}>
            <section class={`thread-list-pane flex min-w-0 flex-col ${listClass()}`} style={listStyle()}>
              <SelectionToolbar
                count={selectionCount()} all={!!selection().all && selection().exceptions.size === 0}
                disabled={!selectionReady()} selecting={selectingAll()} busy={bulkBusy()} progress={bulkProgress()}
                archiveLabel={inUserLabel() ? `Remove "${activeUserLabelName()}"` : undefined}
                scope={selection().all
                  ? searching() && needsServer(searchQ()) ? `Selection covers loaded ${isDemo ? "demo" : "Gmail"} results only.` : "Selection includes matching mail saved on this PC, including unloaded rows. New arrivals are excluded."
                  : "Select all matching conversations saved on this PC, including unloaded rows"}
                onSelectAll={() => void checkAll()} onClear={clearSelection} onRead={() => void markSelected(true)} onUnread={() => void markSelected(false)}
                onArchive={inInbox() || inUserLabel() ? () => void bulkArchive() : undefined}
                onStar={() => void bulkStar()}
                onTrash={label() !== "TRASH" ? () => void bulkTrash() : undefined}
                onStop={stopBulkAction}
              />
              <Show when={searching()}>
                <div class="flex min-h-9 shrink-0 flex-wrap items-center gap-2 border-b border-divider px-4 py-1 text-xs text-muted" role="status">
                  <Show
                    when={serverState() === "loading"}
                    fallback={
                      <span>
                        {serverState() === "error"
                          ? `Couldn't reach ${isDemo ? "the demo mailbox" : "Gmail"} · showing mail saved on this PC`
                          : serverState() === "done"
                            ? `${rows().length.toLocaleString()} loaded results from ${isDemo ? "the demo mailbox" : "Gmail"} and this PC`
                            : "Results from this PC"}
                      </span>
                    }
                  >
                    <span class="inline-block size-3 animate-spin rounded-full border-2 border-primary border-t-transparent" />
                    <span>{isDemo ? "Searching the demo mailbox…" : "Searching all of Gmail…"}</span>
                  </Show>
                  <Show when={serverState() === "error"}>
                    <button class="rounded-full px-2 py-1 font-medium text-primary hover:bg-hover" onClick={() => setServerRetry((n) => n + 1)}>{isDemo ? "Retry search" : "Retry Gmail search"}</button>
                  </Show>
                </div>
              </Show>
              <Show when={tabsOn()}>
                <InboxTabs
                  counts={categoryCounts()}
                  current={category()}
                  onSelect={(c) =>
                    batch(() => {
                      setCategory(c);
                      setSelected(null);
                      setLimit(PAGE);
                    })
                  }
                />
              </Show>
              <div class="min-h-0 flex-1">
              <ThreadList
                threads={rows()}
                selectedId={selected()}
                cursor={cursor()}
                loading={listLoading()}
                empty={empty()}
                actions={actions}
                isChecked={checked}
                onCheck={checkThread}
                selectionDisabled={bulkBusy() || selectingAll() || !selectionReady()}
                viewKey={selectionScope()}
                inInbox={inInbox()}
                compactLayout={!!selected() && layout() === "right"}
                accountColors={accountColors()}
                onOpen={openThread}
                onPrefetch={prefetchThread}
                onEndReached={loadMore}
                onCopyCode={(c, t) => void copyCode(c, t)}
              />
              </div>
            </section>
            <Show when={selected() && layout() === "right"}>
              <div
                class="group relative z-20 flex w-2 -mx-1 shrink-0 cursor-col-resize select-none items-center justify-center transition-colors hover:bg-primary/20 active:bg-primary/30"
                onPointerDown={startResizeWidth}
                onDblClick={() => uiPrefs.setSplitWidth(420)}
                title="Drag to resize panels (Double-click to reset)"
              >
                <div class="h-8 w-1 rounded-full bg-outline/30 group-hover:bg-primary transition-colors" />
              </div>
            </Show>
            <Show when={selected() && layout() === "bottom"}>
              <div
                class="group relative z-20 flex h-2 -my-1 shrink-0 cursor-row-resize select-none items-center justify-center transition-colors hover:bg-primary/20 active:bg-primary/30"
                onPointerDown={startResizeHeight}
                onDblClick={() => uiPrefs.setSplitHeight(280)}
                title="Drag to resize panels (Double-click to reset)"
              >
                <div class="h-1 w-8 rounded-full bg-outline/30 group-hover:bg-primary transition-colors" />
              </div>
            </Show>
            <Show when={selected()}>
              <section class={`reader-pane min-h-0 min-w-0 flex-1 ${layout() === "bottom" ? "border-t border-divider" : ""}`}>
                <Reader
                  messages={messages()}
                  accountId={selectedAccount()}
                  labels={labels()}
                  loading={msgLoading()}
                  error={bodyError()}
                  onRetry={() => {
                    const id = selected();
                    if (id) void loadThread(id, true);
                  }}
                  onBack={() => setSelected(null)}
                  onCopyCode={(c, m) => void copyCode(c, current(), m)}
                  onOpenSignInLink={(href, m) => openSignInLink(href, m)}
                  onOtpChanged={() => {
                    const id = selected();
                    if (id) void loadThread(id, true);
                  }}
                  onArchive={
                    inInbox() || inUserLabel()
                      ? () => {
                          const t = current();
                          if (t) archive(t);
                        }
                      : undefined
                  }
                  archiveLabel={inUserLabel() ? `Remove "${activeUserLabelName()}"` : "Archive"}
                  onRestoreInbox={
                    label() === "TRASH"
                      ? () => {
                          const t = current();
                          if (t) restoreToInbox(t);
                        }
                      : label() === "SPAM"
                        ? () => {
                            const t = current();
                            if (t) notSpam(t);
                          }
                        : undefined
                  }
                  restoreLabel={label() === "SPAM" ? "Not spam" : "Move to Inbox"}
                  onTrash={() => {
                    const t = current();
                    if (t) trash(t);
                  }}
                  onSpam={() => {
                    const t = current();
                    if (t) markSpam(t);
                  }}
                  onLabels={() => {
                    const t = current();
                    if (t) void openLabelPicker(t);
                  }}
                  onToggleRead={() => {
                    const t = current();
                    if (t) setRead(t, t.unread);
                  }}
                  onToggleStar={() => {
                    const t = current();
                    if (t) toggleStar(t);
                  }}
                  onToggleImportant={() => {
                    const t = current();
                    if (t) toggleImportant(t);
                  }}
                  onLink={(href, text) => void openLink(href, text)}
                  onAttachment={(m, a, open) => void attachment(m, a, open)}
                  emailDark={prefs()?.email_dark ?? "smart"}
                  onCompose={(m, mode) => void answer(m, mode)}
                  onEditDraft={(m) => editDraftMessage(m, selectedAccount())}
                  onMoveCategory={(c) => {
                    const t = current();
                    if (t) void moveToTab(t, c);
                  }}
                  onQuickSend={quickSend}
                  onToggleEmailDark={async () => {
                    const cur = prefs()?.email_dark ?? "smart";
                    const next = cur === "original" ? "smart" : "original";
                    await setPref("email_dark", next);
                  }}
                />
              </section>
            </Show>
          </Show>
        </main>
      </div>
      <Show when={compose()} keyed>
        {(c) => (
          <ErrorBoundary
            fallback={(err, reset) => (
              <div role="alert" class="fixed bottom-0 right-5 z-40 flex h-16 max-w-full items-center gap-3 rounded-t-2xl bg-surface-high px-5 text-sm text-ink shadow-2xl">
                <span>Couldn't open composer: {err instanceof Error ? err.message : "unknown error"}</span>
                <button class="rounded-full px-2.5 py-1 text-xs font-medium text-primary hover:bg-hover" onClick={() => { reset(); setCompose(null); }}>Dismiss</button>
              </div>
            )}
          >
            <Suspense
              fallback={
                <div role="status" class="fixed bottom-0 right-5 z-40 flex h-16 max-w-full items-center gap-3 rounded-t-2xl bg-surface-high px-5 text-sm text-muted shadow-2xl">
                  <span>Opening message…</span>
                  <button
                    aria-label="Cancel compose"
                    class="grid size-7 place-items-center rounded-full text-muted hover:bg-hover hover:text-ink"
                    onClick={() => setCompose(null)}
                  >
                    ×
                  </button>
                </div>
              }
            >
              <Compose
                title={c.title}
                initial={c.initial}
                accountId={c.accountId}
                accounts={accounts()}
                canPickAccount={c.canPick}
                startMaximized={c.startMaximized}
                onSend={(d, a) => void sendDraft(d, a)}
                onClose={closeCompose}
                onDiscard={(d, a) => void discardCompose(d, a)}
              />
            </Suspense>
          </ErrorBoundary>
        )}
      </Show>
      <Show when={palette()}>
        <CommandPalette
          commands={paletteCommands()}
          onSearch={(q) => batch(() => (setSelected(null), setQuery(q)))}
          onClose={() => setPalette(false)}
        />
      </Show>
      <Show when={help()}>
        <ShortcutsHelp onClose={() => setHelp(false)} />
      </Show>
      <Show when={settings() && status()}>
        <SettingsPanel
          status={status()!}
          initialAccountId={isDemo && urlParams?.get("settings") === "account" ? 1 : null}
          onClose={() => setSettings(false)}
          onAutostart={(v) => void updateSetting(() => api.setAutostart(v))}
          onCloseBehavior={(quit) => void updateSetting(() => api.setDestroyOnClose(quit))}
          onNotifications={(m: NotificationMode) => void updateSetting(() => api.setNotifications(m))}
          prefs={prefs() ?? status()!.prefs}
          onPref={(k, v) => void setPref(k, v)}
          accounts={accounts()}
          onAddAccount={() => {
            setSettings(false);
            setOnboarding({ mode: "add" });
          }}
          onRemoveAccount={(id) => void removeAccount(id)}
          onSyncWindow={(id, w) => void setSyncWindow(id, w)}
          onAccountNotify={(id, m) => void updateSetting(() => api.setNotifications(m, id))}
          onPauseHistory={(id, pause) => void pauseHistory(id, pause)}
          onAccountSettings={(id, st) => void updateSetting(() => api.setAccountSettings(id, st))}
          update={updateState()}
          onCheckUpdate={() => void checkUpdates(false)}
          onDownloadUpdate={() => void downloadUpdate()}
          onInstallUpdate={() => void installUpdate()}
          onOpenUpdateDialog={() => setUpdateModalOpen(true)}
          onCacheUpdated={() => {
            void refetchStatus();
            setTick((n) => n + 1);
          }}
        />
      </Show>
      <Show when={updateModalOpen() && updateState()}>
        {(upd) => (
          <UpdateDialog
            state={upd()}
            onCheck={() => void checkUpdates(true)}
            onDownload={() => void downloadUpdate()}
            onInstall={() => void installUpdate()}
            onDismiss={() => void dismissUpdate()}
            onClose={() => setUpdateModalOpen(false)}
          />
        )}
      </Show>
      <Show when={onboarding() && status()}>
        <Onboarding
          mode={onboarding()!.mode}
          resume={onboarding()!.resume}
          clientConfigured={status()!.clientConfigured}
          clientConfigPath={status()!.clientConfigPath}
          onRecheck={() => void refetchStatus()}
          prefs={prefs() ?? status()!.prefs}
          onPref={(k, v) => void setPref(k, v)}
          history={(id) => syncs()[id]?.history ?? null}
          onSignedIn={() => {
            void refetchStatus();
            setTick((n) => n + 1);
          }}
          onClose={() => {
            setOnboarding(null);
            void refetchStatus();
          }}
        />
      </Show>
      <Show when={isDemo && demoToast()}>
        <DemoToast
          from={DEMO.otpFrom}
          code={DEMO.otpCode}
          subject={DEMO.otpSubject}
          onCopy={() => {
            const row = rows().find((t) => t.threadId === DEMO.otpThreadId);
            void copyCode(DEMO.otpCode, row);
          }}
          onOpen={() => {
            setDemoToast(false);
            const list = rows();
            const row = list.find((t) => t.threadId === DEMO.otpThreadId);
            if (row) void openThread(row, list.indexOf(row));
          }}
          onDismiss={() => setDemoToast(false)}
        />
      </Show>
      <Show when={labelModal()}>
        {(modal) => (
          <LabelPicker
            subject={modal().thread.subject}
            labels={labels()}
            activeIds={modal().baseLabels}
            onToggle={(l, apply) => toggleThreadLabel(modal().thread, l, apply)}
            onCreate={(name) => createAndRefreshLabel(modal().thread, name)}
            onClose={() => setLabelModal(null)}
          />
        )}
      </Show>
      <DialogHost />
      <SnackbarHost />
    </div>
  );
}
