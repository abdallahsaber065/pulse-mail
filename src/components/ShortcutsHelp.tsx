import { For, onCleanup, onMount } from "solid-js";
import Icon from "./Icon";
import { SHORTCUT_GROUPS } from "../lib/shortcuts";

export default function ShortcutsHelp(p: { onClose(): void }) {
  onMount(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" || e.key === "?") {
        e.preventDefault();
        e.stopPropagation();
        p.onClose();
      }
    };
    window.addEventListener("keydown", onKey, true);
    onCleanup(() => window.removeEventListener("keydown", onKey, true));
  });
  return (
    <div class="fixed inset-0 z-50 grid place-items-center bg-black/40 p-4 animate-fade-in" onClick={p.onClose} role="dialog" aria-modal="true" aria-label="Keyboard shortcuts">
      <div class="max-h-[85vh] w-[620px] max-w-full overflow-y-auto rounded-[28px] bg-surface-high p-6 shadow-2xl animate-dialog-in" onClick={(e) => e.stopPropagation()}>
        <div class="mb-4 flex items-center">
          <h2 class="flex-1 font-display text-xl text-text">Keyboard shortcuts</h2>
          <button class="grid size-9 place-items-center rounded-full text-muted hover:bg-hover" onClick={p.onClose} title="Close" aria-label="Close">
            <Icon name="close" />
          </button>
        </div>
        <div class="grid gap-6 sm:grid-cols-2">
          <For each={SHORTCUT_GROUPS}>
            {(group) => (
              <section>
                <h3 class="mb-2 text-[11px] font-semibold uppercase tracking-wider text-primary">{group.title}</h3>
                <dl class="grid grid-cols-[max-content_1fr] items-center gap-x-4 gap-y-2 text-sm">
                  <For each={group.items}>
                    {([keys, what]) => (
                      <>
                        <dt>
                          <kbd class="rounded-md border border-outline bg-surface-container px-1.5 py-0.5 font-mono text-xs">{keys}</kbd>
                        </dt>
                        <dd class="text-muted">{what}</dd>
                      </>
                    )}
                  </For>
                </dl>
              </section>
            )}
          </For>
        </div>
      </div>
    </div>
  );
}
