import { createMemo, createSignal, For, onCleanup, onMount, Show } from "solid-js";
import Icon from "./Icon";
import { canCreateLabel, filterUserLabels } from "../lib/labels";
import type { Label } from "../lib/types";

interface Props {
  subject?: string;
  labels: Label[];
  activeIds: string[];
  onToggle(label: Label, apply: boolean): void | Promise<void>;
  onCreate(name: string): Promise<Label | null>;
  onClose(): void;
}

export default function LabelPicker(p: Props) {
  const [query, setQuery] = createSignal("");
  const [busyId, setBusyId] = createSignal<string | null>(null);
  const [creating, setCreating] = createSignal(false);
  let inputRef: HTMLInputElement | undefined;

  onMount(() => {
    inputRef?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        p.onClose();
      }
    };
    window.addEventListener("keydown", onKey, true);
    onCleanup(() => window.removeEventListener("keydown", onKey, true));
  });

  const activeSet = createMemo(() => new Set(p.activeIds));
  const filtered = createMemo(() => filterUserLabels(p.labels, query()));
  const canCreate = createMemo(() => canCreateLabel(p.labels, query()));

  const toggle = async (l: Label) => {
    if (busyId()) return;
    const next = !activeSet().has(l.id);
    setBusyId(l.id);
    try {
      await p.onToggle(l, next);
    } finally {
      setBusyId(null);
    }
  };

  const createAndApply = async () => {
    const name = query().trim();
    if (!name || creating()) return;
    setCreating(true);
    try {
      const created = await p.onCreate(name);
      if (created) {
        setQuery("");
        await p.onToggle(created, true);
      }
    } finally {
      setCreating(false);
    }
  };

  return (
    <div
      class="fixed inset-0 z-50 flex items-center justify-center bg-black/35 p-4"
      role="dialog"
      aria-modal="true"
      aria-label="Apply labels"
      onClick={() => p.onClose()}
    >
      <div
        class="flex w-full max-w-sm flex-col overflow-hidden rounded-2xl bg-surface-high text-text shadow-2xl ring-1 ring-outline/20 animate-pop-in"
        onClick={(e) => e.stopPropagation()}
      >
        <div class="flex items-center gap-2 border-b border-divider px-4 py-3">
          <Icon name="label" size={18} class="text-primary" />
          <div class="min-w-0 flex-1">
            <h2 class="text-sm font-semibold">Labels</h2>
            <Show when={p.subject}>
              <p class="truncate text-xs text-muted">{p.subject}</p>
            </Show>
          </div>
          <button
            type="button"
            class="grid size-8 place-items-center rounded-full text-muted hover:bg-hover hover:text-text"
            aria-label="Close label picker"
            onClick={() => p.onClose()}
          >
            <Icon name="close" size={18} />
          </button>
        </div>

        <div class="border-b border-divider px-3 py-2">
          <div class="flex h-9 items-center gap-2 rounded-xl bg-surface px-3 ring-1 ring-outline/25 focus-within:ring-2 focus-within:ring-primary/50">
            <Icon name="search" size={16} class="text-muted" />
            <input
              ref={inputRef}
              type="text"
              class="no-ring min-w-0 flex-1 bg-transparent text-xs text-text placeholder:text-faint"
              placeholder="Search or create label…"
              value={query()}
              onInput={(e) => setQuery(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && canCreate()) {
                  e.preventDefault();
                  void createAndApply();
                }
              }}
            />
            <Show when={query()}>
              <button
                type="button"
                class="text-xs text-muted hover:text-text"
                aria-label="Clear search"
                onClick={() => setQuery("")}
              >
                ×
              </button>
            </Show>
          </div>
        </div>

        <div class="max-h-64 overflow-y-auto p-1.5">
          <For
            each={filtered()}
            fallback={
              <Show when={!canCreate()}>
                <div class="px-3 py-6 text-center text-xs text-muted">
                  No labels yet. Type a name above to create one.
                </div>
              </Show>
            }
          >
            {(l) => {
              const checked = () => activeSet().has(l.id);
              return (
                <button
                  type="button"
                  role="menuitemcheckbox"
                  aria-checked={checked()}
                  disabled={busyId() === l.id}
                  class="flex h-9 w-full items-center gap-2.5 rounded-xl px-3 text-left text-xs transition-colors hover:bg-hover disabled:opacity-60"
                  onClick={() => void toggle(l)}
                >
                  <span
                    class={`grid size-4 shrink-0 place-items-center rounded border transition-colors ${
                      checked()
                        ? "border-primary bg-primary text-primary-fg"
                        : "border-outline bg-transparent"
                    }`}
                  >
                    <Show when={checked()}>
                      <Icon name="check" size={12} />
                    </Show>
                  </span>
                  <Icon name="label" size={15} class="shrink-0 text-muted" />
                  <span class="min-w-0 flex-1 truncate font-medium">{l.name}</span>
                </button>
              );
            }}
          </For>

          <Show when={canCreate()}>
            <button
              type="button"
              disabled={creating()}
              class="mt-1 flex h-9 w-full items-center gap-2 rounded-xl px-3 text-left text-xs font-medium text-primary hover:bg-primary/10 disabled:opacity-60"
              onClick={() => void createAndApply()}
            >
              <Icon name="add" size={16} />
              <span class="truncate">
                {creating() ? "Creating…" : `Create "${query().trim()}"`}
              </span>
            </button>
          </Show>
        </div>

        <div class="flex items-center justify-between border-t border-divider px-4 py-2.5">
          <span class="text-[11px] text-faint">Changes apply immediately</span>
          <button
            type="button"
            class="h-8 rounded-full bg-primary px-4 text-xs font-medium text-primary-fg hover:brightness-110"
            onClick={() => p.onClose()}
          >
            Done
          </button>
        </div>
      </div>
    </div>
  );
}
