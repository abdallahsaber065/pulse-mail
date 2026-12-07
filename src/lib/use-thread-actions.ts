import { createSignal, type Setter } from "solid-js";
import { CATEGORY_TABS } from "../components/InboxTabs";
import { snack } from "../components/Snackbar";
import type { RowActions } from "../components/ThreadList";
import { api, isDemo } from "./api";
import type { SelectionOverride } from "./use-selection";
import type { Category, Label, Message, ThreadRow } from "./types";

export type ThreadActionRef = Pick<ThreadRow, "threadId" | "unread" | "starred" | "important"> & {
  accountId: number | null;
  subject?: string;
};

export interface ThreadActionsDeps {
  selected(): string | null;
  setSelected(id: string | null): void;
  /** Called when the currently open thread is removed from the active view (e.g. Archive/Trash/Spam). */
  advanceAfterRemove?(threadId: string): void;
  accountView(): number | null;
  label(): string;
  labels(): Label[];
  inInbox(): boolean;
  inUserLabel(): boolean;
  category(): Category | null;
  msgsThread(): string | null;
  messages(): Message[];
  overrides(): Record<string, SelectionOverride>;
  setOverrides: Setter<Record<string, SelectionOverride>>;
  settled: Set<string>;
  refetchLabels(): Promise<unknown> | void;
}

export function createThreadActions(d: ThreadActionsDeps) {
  const [labelModal, setLabelModal] = createSignal<{ thread: ThreadActionRef; baseLabels: string[] } | null>(null);

  const activeUserLabelName = () => d.labels().find((l) => l.id === d.label())?.name ?? "label";
  const releaseOpen = (threadId: string) => {
    if (d.selected() !== threadId) return;
    if (d.advanceAfterRemove) d.advanceAfterRemove(threadId);
    else d.setSelected(null);
  };

  const modify = async (t: ThreadActionRef, change: SelectionOverride, add: string[], remove: string[]) => {
    const threadId = t.threadId;
    const prev = d.overrides()[threadId];
    d.setOverrides((o) => ({ ...o, [threadId]: { ...o[threadId], ...change } }));
    try {
      await api.modifyThread(threadId, add, remove, t.accountId);
      d.settled.add(threadId);
      if (isDemo) void d.refetchLabels();
      return true;
    } catch (e) {
      d.setOverrides((o) => {
        const n = { ...o };
        if (prev) n[threadId] = prev;
        else delete n[threadId];
        return n;
      });
      snack((e as Error).message);
      return false;
    }
  };

  const archive = (t: ThreadActionRef) => {
    releaseOpen(t.threadId);
    if (d.inUserLabel()) {
      const target = d.label();
      const name = activeUserLabelName();
      void modify(t, { removedFromLabel: target }, [], [target]).then((ok) => {
        if (ok)
          snack(`Removed from ${name}`, {
            action: { label: "Undo", run: () => void modify(t, { removedFromLabel: undefined }, [target], []) },
          });
      });
      return;
    }
    void modify(t, { removedFromLabel: "INBOX" }, [], ["INBOX"]).then((ok) => {
      if (ok)
        snack("Conversation archived", {
          action: { label: "Undo", run: () => void modify(t, { removedFromLabel: undefined }, ["INBOX"], []) },
        });
    });
  };

  const restoreToInbox = (t: ThreadActionRef) => {
    releaseOpen(t.threadId);
    void modify(t, { removedFromLabel: "TRASH", removed: true }, ["INBOX"], ["TRASH"]).then((ok) => {
      if (ok)
        snack("Conversation moved to Inbox", {
          action: { label: "Undo", run: () => void modify(t, { removed: false }, ["TRASH"], ["INBOX"]) },
        });
    });
  };

  const notSpam = (t: ThreadActionRef) => {
    releaseOpen(t.threadId);
    void modify(t, { removedFromLabel: "SPAM", removed: true }, ["INBOX"], ["SPAM"]).then((ok) => {
      if (ok)
        snack("Marked as not spam", {
          action: { label: "Undo", run: () => void modify(t, { removed: false }, ["SPAM"], ["INBOX"]) },
        });
    });
  };

  const trash = (t: ThreadActionRef) => {
    releaseOpen(t.threadId);
    void modify(t, { removedFromLabel: "INBOX", removed: true }, ["TRASH"], ["INBOX"]).then((ok) => {
      if (ok)
        snack("Conversation moved to trash", {
          action: { label: "Undo", run: () => void modify(t, { removed: false }, ["INBOX"], ["TRASH"]) },
        });
    });
  };

  const markSpam = (t: ThreadActionRef) => {
    releaseOpen(t.threadId);
    void modify(t, { removedFromLabel: "INBOX", removed: true }, ["SPAM"], ["INBOX"]).then((ok) => {
      if (ok)
        snack("Marked as spam", {
          action: { label: "Undo", run: () => void modify(t, { removed: false }, ["INBOX"], ["SPAM"]) },
        });
    });
  };

  const toggleImportant = (t: ThreadActionRef) => {
    const next = !t.important;
    void modify(t, { important: next }, next ? ["IMPORTANT"] : [], next ? [] : ["IMPORTANT"]).then((ok) => {
      if (ok) snack(next ? "Marked as important" : "Marked as not important");
    });
  };

  /** `quiet`: an implicit read-on-open (row click, toast, deep link) — no snackbar. */
  const setRead = (t: ThreadActionRef, read: boolean, quiet = false) => {
    if (!read && d.selected() === t.threadId) d.setSelected(null);
    void modify(t, { unread: !read }, read ? [] : ["UNREAD"], read ? ["UNREAD"] : []).then((ok) => {
      if (ok && !quiet) snack(read ? "Marked as read" : "Marked as unread");
    });
  };

  const toggleStar = (t: ThreadActionRef) => {
    const next = !t.starred;
    void modify(t, { starred: next }, next ? ["STARRED"] : [], next ? [] : ["STARRED"]).then((ok) => {
      if (ok) snack(next ? "Starred conversation" : "Removed star");
    });
  };

  const moveToTab = async (t: ThreadActionRef, c: Category) => {
    const others = CATEGORY_TABS.map((x) => x.id).filter((x) => x !== c);
    const prev = d.overrides()[t.threadId];
    const sourceCategory = d.category();
    d.setOverrides((o) => ({
      ...o,
      [t.threadId]: {
        ...o[t.threadId],
        removedFromCategory: sourceCategory ?? undefined,
        category: c,
      },
    }));
    try {
      await api.modifyThread(t.threadId, [c], others, t.accountId);
      d.settled.add(t.threadId);
      snack(`Moved to ${CATEGORY_TABS.find((x) => x.id === c)?.name ?? "tab"}`, {
        action: {
          label: "Undo",
          run: () => {
            d.setOverrides((o) => {
              const n = { ...o };
              if (prev) n[t.threadId] = prev;
              else delete n[t.threadId];
              return n;
            });
            void api.modifyThread(t.threadId, sourceCategory ? [sourceCategory] : [], [c], t.accountId);
          },
        },
      });
    } catch (e) {
      d.setOverrides((o) => {
        const n = { ...o };
        if (prev) n[t.threadId] = prev;
        else delete n[t.threadId];
        return n;
      });
      snack((e as Error).message);
    }
  };

  const openLabelPicker = async (t: ThreadActionRef) => {
    let baseLabels: string[] = [];
    if (d.msgsThread() === t.threadId) {
      baseLabels = [...new Set(d.messages().flatMap((m) => m.labelIds))];
    } else {
      try {
        const list = await api.thread(t.threadId, t.accountId);
        baseLabels = [...new Set(list.flatMap((m) => m.labelIds))];
      } catch {
        baseLabels = [];
      }
    }
    setLabelModal({ thread: t, baseLabels });
  };

  const toggleThreadLabel = async (t: ThreadActionRef, l: Label, apply: boolean) => {
    const prevOv = d.overrides()[t.threadId];
    const added = new Set(prevOv?.addedLabels ?? []);
    const removed = new Set(prevOv?.removedLabels ?? []);
    if (apply) {
      added.add(l.id);
      removed.delete(l.id);
    } else {
      added.delete(l.id);
      removed.add(l.id);
    }
    const change: SelectionOverride = {
      addedLabels: [...added],
      removedLabels: [...removed],
      ...(d.label() === l.id && !apply ? { removedFromLabel: l.id } : {}),
      ...(d.label() === l.id && apply ? { removedFromLabel: undefined } : {}),
    };
    const ok = await modify(t, change, apply ? [l.id] : [], apply ? [] : [l.id]);
    if (ok) {
      setLabelModal((cur) => {
        if (!cur || cur.thread.threadId !== t.threadId) return cur;
        const nextBase = apply
          ? cur.baseLabels.includes(l.id) ? cur.baseLabels : [...cur.baseLabels, l.id]
          : cur.baseLabels.filter((id) => id !== l.id);
        return { ...cur, baseLabels: nextBase };
      });
      void d.refetchLabels();
      snack(apply ? `Labeled "${l.name}"` : `Removed "${l.name}"`);
    }
  };

  const createAndRefreshLabel = async (t: ThreadActionRef, name: string): Promise<Label | null> => {
    try {
      const created = await api.createLabel(name, t.accountId ?? d.accountView());
      await d.refetchLabels();
      return created;
    } catch (e) {
      snack((e as Error).message);
      return null;
    }
  };

  const actions: RowActions = {
    get archive() {
      return d.inInbox() || d.inUserLabel() ? archive : undefined;
    },
    get archiveTitle() {
      return d.inUserLabel() ? `Remove "${activeUserLabelName()}"` : "Archive";
    },
    get untrash() {
      return d.label() === "TRASH" ? restoreToInbox : undefined;
    },
    get notSpam() {
      return d.label() === "SPAM" ? notSpam : undefined;
    },
    labelPicker: (t) => void openLabelPicker(t),
    trash,
    markSpam,
    toggleRead: (t) => setRead(t, t.unread),
    toggleStar,
    toggleImportant,
    moveToCategory: (t, c) => void moveToTab(t, c),
  };

  return {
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
  };
}
