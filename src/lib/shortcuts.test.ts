import { afterEach, describe, expect, it, vi } from "vitest";
import { installShortcuts, SHORTCUT_GROUPS, SHORTCUTS, type ShortcutHandlers } from "./shortcuts";

function makeHandlers(overrides: Partial<ShortcutHandlers> = {}): ShortcutHandlers {
  return {
    next: vi.fn(),
    prev: vi.fn(),
    open: vi.fn(),
    back: vi.fn(),
    focusSearch: vi.fn(),
    goto: vi.fn(),
    copyCode: vi.fn(),
    compose: vi.fn(),
    reply: vi.fn(),
    refresh: vi.fn(),
    toggleHelp: vi.fn(),
    archive: vi.fn(),
    star: vi.fn(),
    markRead: vi.fn(),
    markUnread: vi.fn(),
    labelPicker: vi.fn(),
    switchAccount: vi.fn(),
    settings: vi.fn(),
    ...overrides,
  };
}

describe("keyboard shortcuts", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("handles 'l' for labels and Ctrl+0..9 for account switching", () => {
    const listeners = new Map<string, (e: KeyboardEvent) => void>();
    vi.stubGlobal("window", {
      addEventListener: (type: string, fn: (e: KeyboardEvent) => void) => listeners.set(type, fn),
      removeEventListener: (type: string) => listeners.delete(type),
    });
    vi.stubGlobal("document", {
      querySelector: () => null,
    });

    const handlers = makeHandlers();
    const remove = installShortcuts(handlers);
    const dispatch = (init: Partial<KeyboardEvent>) => {
      const preventDefault = vi.fn();
      listeners.get("keydown")?.({
        key: "",
        ctrlKey: false,
        metaKey: false,
        shiftKey: false,
        altKey: false,
        target: null,
        preventDefault,
        ...init,
      } as unknown as KeyboardEvent);
      return preventDefault;
    };

    const pdL = dispatch({ key: "l" });
    expect(handlers.labelPicker).toHaveBeenCalledTimes(1);
    expect(pdL).toHaveBeenCalled();

    const pd0 = dispatch({ key: "0", ctrlKey: true });
    expect(handlers.switchAccount).toHaveBeenCalledWith(0);
    expect(pd0).toHaveBeenCalled();

    const pd2 = dispatch({ key: "2", ctrlKey: true });
    expect(handlers.switchAccount).toHaveBeenCalledWith(2);
    expect(pd2).toHaveBeenCalled();

    // Ignored when a modal is open
    vi.stubGlobal("document", {
      querySelector: () => ({}) as Element,
    });
    dispatch({ key: "l" });
    dispatch({ key: "1", ctrlKey: true });
    expect(handlers.labelPicker).toHaveBeenCalledTimes(1);
    expect(handlers.switchAccount).toHaveBeenCalledTimes(2);

    remove();
    expect(listeners.has("keydown")).toBe(false);
  });

  it("keeps SHORTCUTS flattened from SHORTCUT_GROUPS", () => {
    expect(SHORTCUTS.length).toBe(SHORTCUT_GROUPS.reduce((n, g) => n + g.items.length, 0));
    expect(SHORTCUTS.some(([k]) => k === "l")).toBe(true);
  });
});
