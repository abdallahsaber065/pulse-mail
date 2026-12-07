import { createEffect, createMemo, createSignal, on, onCleanup, type Accessor, type Setter } from "solid-js";
import { snack } from "../components/Snackbar";
import { api } from "./api";
import { needsServer } from "./search";
import { emptySelection, isSelected, selectAll, selectedCount, threadKey, toggleSelected, type ThreadKey } from "./selection";
import type { Category, Label, ThreadRow } from "./types";

export interface SelectionOverride {
  unread?: boolean;
  starred?: boolean;
  important?: boolean;
  category?: Category;
  removed?: boolean;
  removedFromCategory?: string;
  removedFromLabel?: string;
  addedLabels?: string[];
  removedLabels?: string[];
}

export interface SelectionControllerDeps {
  rows(): ThreadRow[];
  selected(): string | null;
  setSelected(id: string | null): void;
  accountView(): number | null;
  label(): string;
  labels(): Label[];
  inUserLabel(): boolean;
  tabsOn(): boolean;
  category(): Category | null;
  query(): string;
  debounced(): string;
  searchQ(): string;
  searching(): boolean;
  threadsLoading(): boolean;
  serverState(): "idle" | "loading" | "done" | "error";
  setOverrides: Setter<Record<string, SelectionOverride>>;
  settled: Set<string>;
  bumpTick(): void;
  refetchLabels(): void;
  refetchStatus(): void;
}

export function createSelectionController(d: SelectionControllerDeps) {
  const [selection, setSelection] = createSignal(emptySelection());
  const [members, setMembers] = createSignal<ReadonlySet<string>>(new Set());
  const [selectingAll, setSelectingAll] = createSignal(false);
  const [bulkBusy, setBulkBusy] = createSignal(false);
  const [bulkProgress, setBulkProgress] = createSignal("");
  let selectionEpoch = 0;
  let stopBulk = false;

  const selectionCount = () => selectedCount(selection());
  const selectionScope = createMemo(() =>
    JSON.stringify([d.accountView(), d.label(), d.tabsOn() ? d.category() : null, d.searchQ()]),
  );
  const selectionReady = () =>
    !d.threadsLoading() &&
    d.query().trim() === d.debounced().trim() &&
    (!d.searching() || !needsServer(d.searchQ()) || d.serverState() === "done" || d.serverState() === "error");

  createEffect(
    on(
      selectionScope,
      () => {
        selectionEpoch++;
        stopBulk = true;
        setSelection(emptySelection());
        setMembers(new Set<string>());
        setSelectingAll(false);
        d.setSelected(null);
      },
      { defer: true },
    ),
  );

  const selectionKey = (key: string): ThreadKey => {
    const at = key.indexOf(":");
    return { accountId: Number(key.slice(0, at)), threadId: key.slice(at + 1) };
  };

  const checkAll = async () => {
    if (!selectionReady() || selectingAll() || bulkBusy()) return;
    const epoch = ++selectionEpoch;
    setSelectingAll(true);
    try {
      const source =
        d.searching() && needsServer(d.searchQ())
          ? { kind: "threads" as const, threads: d.rows().map(({ accountId, threadId }) => ({ accountId, threadId })) }
          : { kind: "view" as const, accountId: d.accountView(), labelId: d.label(), category: d.tabsOn() ? d.category() : null, query: d.searchQ() };
      const all = await api.createSelection(source);
      if (epoch !== selectionEpoch) return;
      setSelection(selectAll(all));
    } catch (e) {
      if (epoch === selectionEpoch) snack((e as Error).message);
    } finally {
      if (epoch === selectionEpoch) setSelectingAll(false);
    }
  };

  const allSelection: Accessor<ReturnType<typeof emptySelection>["all"]> = () => selection().all;
  createEffect(() => {
    const all = allSelection();
    const keys = d.rows().map(({ accountId, threadId }) => ({ accountId, threadId }));
    if (!all) return;
    let live = true;
    onCleanup(() => {
      live = false;
    });
    const pages: Promise<ThreadKey[]>[] = [];
    for (let i = 0; i < keys.length; i += 5000) pages.push(api.selectionMembers(all.id, keys.slice(i, i + 5000)));
    void Promise.all(pages).then(
      (found) => {
        if (live) setMembers(new Set(found.flat().map(threadKey)));
      },
      () => {
        if (live) setMembers(new Set<string>());
      },
    );
  });

  const checked = (t: ThreadRow) => isSelected(selection(), threadKey(t), members().has(threadKey(t)));
  const checkThread = (t: ThreadRow) => {
    if (bulkBusy() || selectingAll() || !selectionReady()) return;
    if (selection().all && !members().has(threadKey(t))) return;
    setSelection((s) => toggleSelected(s, threadKey(t)));
  };
  const clearSelection = () => {
    selectionEpoch++;
    setSelection(emptySelection());
    setMembers(new Set<string>());
  };

  const markSelected = async (targetRead: boolean) => {
    if (bulkBusy() || !selectionCount() || !selectionReady()) return;
    const chosen = selection();
    stopBulk = false;
    setBulkBusy(true);
    setBulkProgress(`Marking selected conversations as ${targetRead ? "read" : "unread"}…`);

    const visibleChosen = d.rows().filter((t) => checked(t));
    const toChange = visibleChosen.filter((t) => (targetRead ? t.unread : !t.unread));
    const optimistic: Record<string, SelectionOverride> = {};
    for (const t of visibleChosen) optimistic[t.threadId] = { unread: !targetRead };
    d.setOverrides((o) => ({ ...o, ...optimistic }));

    let changed = 0;
    try {
      if (chosen.all && toChange.length === 0 && chosen.all.total > visibleChosen.length && targetRead) {
        const all = chosen.all;
        const excluded = [...chosen.exceptions].map(selectionKey);
        let offset = 0;
        while (!stopBulk && offset < all.total) {
          const result = await api.markSelectionRead(all.id, offset, offset === 0 ? excluded : []);
          offset = result.nextOffset;
          changed += result.changed;
          if (result.error || result.done) break;
        }
      } else {
        const targets = toChange.length > 0 ? toChange : visibleChosen;
        const add = targetRead ? [] : ["UNREAD"];
        const remove = targetRead ? ["UNREAD"] : [];
        await Promise.all(
          targets.map((t) =>
            api.modifyThread(t.threadId, add, remove, t.accountId).then(
              () => {
                changed++;
                d.settled.add(t.threadId);
              },
              () => {},
            ),
          ),
        );
      }
      clearSelection();
      snack(`${changed > 0 ? changed.toLocaleString() : "Selected conversations"} marked as ${targetRead ? "read" : "unread"}`);
    } catch (e) {
      snack((e as Error).message);
    } finally {
      setBulkBusy(false);
      d.bumpTick();
      d.refetchLabels();
      d.refetchStatus();
    }
  };

  const bulkModify = async (
    progressLabel: string,
    doneSummary: (n: number) => string,
    makeOverride: () => SelectionOverride,
    add: string[],
    remove: string[],
  ) => {
    if (bulkBusy() || !selectionCount() || !selectionReady()) return;
    const targets = d.rows().filter((t) => checked(t));
    if (targets.length === 0) return;
    stopBulk = false;
    setBulkBusy(true);
    setBulkProgress(progressLabel);
    const optimistic: Record<string, SelectionOverride> = {};
    for (const t of targets) {
      optimistic[t.threadId] = makeOverride();
      if ((add.includes("TRASH") || remove.includes(d.label())) && d.selected() === t.threadId) d.setSelected(null);
    }
    d.setOverrides((o) => ({ ...o, ...optimistic }));
    let changed = 0;
    try {
      for (let i = 0; i < targets.length && !stopBulk; i += 10) {
        const batch = targets.slice(i, i + 10);
        await Promise.all(
          batch.map((t) =>
            api.modifyThread(t.threadId, add, remove, t.accountId).then(
              () => {
                changed++;
                d.settled.add(t.threadId);
              },
              () => {},
            ),
          ),
        );
      }
      clearSelection();
      snack(doneSummary(changed || targets.length));
    } catch (e) {
      snack((e as Error).message);
    } finally {
      setBulkBusy(false);
      d.bumpTick();
      d.refetchLabels();
      d.refetchStatus();
    }
  };

  const bulkArchive = () => {
    const targetLabel = d.inUserLabel() ? d.label() : "INBOX";
    const labelText = d.inUserLabel() ? (d.labels().find((l) => l.id === d.label())?.name ?? "label") : "";
    return bulkModify(
      d.inUserLabel() ? `Removing "${labelText}"…` : "Archiving conversations…",
      (n) => (d.inUserLabel() ? `Removed ${n.toLocaleString()} from ${labelText}` : `Archived ${n.toLocaleString()} conversation${n === 1 ? "" : "s"}`),
      () => ({ removedFromLabel: targetLabel }),
      [],
      [targetLabel],
    );
  };

  const bulkStar = () =>
    bulkModify(
      "Starring conversations…",
      (n) => `Starred ${n.toLocaleString()} conversation${n === 1 ? "" : "s"}`,
      () => ({ starred: true }),
      ["STARRED"],
      [],
    );

  const bulkTrash = () =>
    bulkModify(
      "Moving conversations to trash…",
      (n) => `Moved ${n.toLocaleString()} conversation${n === 1 ? "" : "s"} to trash`,
      () => ({ removedFromLabel: d.label(), removed: true }),
      ["TRASH"],
      ["INBOX"],
    );

  return {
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
    stopBulkAction: () => {
      stopBulk = true;
      setBulkProgress("Stopping after this batch…");
    },
  };
}
