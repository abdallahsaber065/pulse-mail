import { createEffect, Show } from "solid-js";
import Icon from "./Icon";

export default function SelectionToolbar(p: {
  count: number; all: boolean; disabled: boolean; selecting: boolean; busy: boolean;
  progress: string; scope: string;
  archiveLabel?: string;
  onSelectAll(): void; onClear(): void; onRead(): void; onUnread?(): void;
  onArchive?(): void; onStar?(): void; onTrash?(): void;
  onStop(): void;
}) {
  return (
    <div class="flex min-h-11 shrink-0 flex-col justify-center gap-1 border-b border-divider px-3 py-1.5" role="toolbar" aria-label="Conversation selection">
      <div class="flex flex-wrap items-center gap-1.5">
        <label class="grid size-8 shrink-0 cursor-pointer place-items-center rounded-full hover:bg-hover" title={p.all ? "Clear selection" : p.scope}>
          <input
            type="checkbox"
            class="size-4 accent-primary"
            aria-label="Select all conversations"
            ref={(el) => createEffect(() => { el.indeterminate = p.count > 0 && !p.all; })}
            checked={p.all && p.count > 0}
            disabled={p.disabled || p.busy || p.selecting}
            onChange={() => p.all ? p.onClear() : p.onSelectAll()}
          />
        </label>
        <span class="shrink-0 whitespace-nowrap text-xs text-muted" role="status">
          {p.selecting ? "Selecting conversations…" : p.busy ? p.progress : p.count ? `${p.count.toLocaleString()} selected` : "Select conversations"}
        </span>
        <Show when={p.count > 0 && !p.busy}>
          <div class="ml-auto flex flex-wrap items-center gap-1">
            <Show when={p.onArchive}>
              <button class="flex h-8 shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full px-2.5 text-xs font-medium text-primary hover:bg-primary/10 disabled:opacity-50" disabled={p.disabled || p.selecting} onClick={p.onArchive}>
                <Icon name="archive" size={17} /> {p.archiveLabel ?? "Archive"}
              </button>
            </Show>
            <Show when={p.onStar}>
              <button class="flex h-8 shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full px-2.5 text-xs font-medium text-primary hover:bg-primary/10 disabled:opacity-50" disabled={p.disabled || p.selecting} onClick={p.onStar}>
                <Icon name="star" size={17} /> Star
              </button>
            </Show>
            <button class="flex h-8 shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full px-2.5 text-xs font-medium text-primary hover:bg-primary/10 disabled:opacity-50" disabled={p.disabled || p.selecting} onClick={p.onRead}>
              <Icon name="markRead" size={17} /> Read
            </button>
            <Show when={p.onUnread}>
              <button class="flex h-8 shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full px-2.5 text-xs font-medium text-primary hover:bg-primary/10 disabled:opacity-50" disabled={p.disabled || p.selecting} onClick={p.onUnread}>
                <Icon name="markUnread" size={17} /> Unread
              </button>
            </Show>
            <Show when={p.onTrash}>
              <button class="flex h-8 shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full px-2.5 text-xs font-medium text-danger hover:bg-danger/10 disabled:opacity-50" disabled={p.disabled || p.selecting} onClick={p.onTrash}>
                <Icon name="trash" size={17} /> Trash
              </button>
            </Show>
            <button class="h-8 shrink-0 whitespace-nowrap rounded-full px-2.5 text-xs text-muted hover:bg-hover" disabled={p.selecting} onClick={p.onClear}>Clear</button>
          </div>
        </Show>
        <Show when={p.busy}>
          <button class="ml-auto h-8 shrink-0 whitespace-nowrap rounded-full px-3 text-xs font-medium text-primary hover:bg-primary/10" onClick={p.onStop}>Stop</button>
        </Show>
      </div>
      <Show when={p.count > 0 && !p.busy}>
        <p class="pl-1 text-xs text-muted">{p.scope}</p>
      </Show>
    </div>
  );
}
