// Gmail-compatible keyboard shortcuts (subset). See docs/DESIGN.md.

export interface ShortcutHandlers {
  next(): void;
  prev(): void;
  open(): void;
  back(): void;
  focusSearch(): void;
  goto(labelId: string): void;
  copyCode(): void;
  compose(): void;
  reply(mode: "reply" | "reply_all" | "forward"): void;
  refresh(): void;
  toggleHelp(): void;
  archive(): void;
  trash?(): void;
  markSpam?(): void;
  star(): void;
  markRead(): void;
  markUnread(): void;
  labelPicker?(): void;
  switchAccount?(index: number): void;
  settings(): void;
}

export interface ShortcutGroup {
  title: string;
  items: [string, string][];
}

export const SHORTCUT_GROUPS: ShortcutGroup[] = [
  {
    title: "Navigation",
    items: [
      ["j / k", "Next / previous conversation"],
      ["Enter or o", "Open conversation"],
      ["u or Esc", "Back to list"],
      ["g then i", "Go to Inbox"],
      ["g then s", "Go to Starred"],
      ["g then t", "Go to Sent"],
      ["g then d", "Go to Drafts"],
      ["Ctrl+1…9 / 0", "Switch account / All inboxes"],
    ],
  },
  {
    title: "Conversation",
    items: [
      ["e", "Archive"],
      ["#", "Move to trash"],
      ["!", "Report spam"],
      ["s", "Star / unstar"],
      ["l", "Apply labels"],
      ["Shift+I / U", "Mark as read / unread"],
      ["Shift+C", "Copy verification code"],
    ],
  },
  {
    title: "Compose & Search",
    items: [
      ["c", "Compose"],
      ["r / a / f", "Reply / reply all / forward"],
      ["Ctrl+Enter", "Send message"],
      ["/", "Search mail"],
    ],
  },
  {
    title: "App",
    items: [
      ["Ctrl+K", "Command palette"],
      ["Shift+R", "Check mail now"],
      [",", "Settings"],
      ["?", "Keyboard shortcuts"],
    ],
  },
];

export const SHORTCUTS: [string, string][] = SHORTCUT_GROUPS.flatMap((g) => g.items);

const GOTO: Record<string, string> = { i: "INBOX", s: "STARRED", t: "SENT", d: "DRAFT" };

export function installShortcuts(h: ShortcutHandlers): () => void {
  let pendingG = 0;
  const onKey = (e: KeyboardEvent) => {
    const target = e.target as HTMLElement | null;
    const typing = target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.isContentEditable);
    if (typing) {
      if (e.key === "Escape") target!.blur();
      return;
    }
    if (document.querySelector('[aria-modal="true"]')) return;
    if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key >= "0" && e.key <= "9") {
      if (h.switchAccount) {
        e.preventDefault();
        h.switchAccount(Number(e.key));
      }
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey) return;

    if (pendingG && Date.now() - pendingG < 1200 && GOTO[e.key]) {
      pendingG = 0;
      e.preventDefault();
      h.goto(GOTO[e.key]);
      return;
    }
    pendingG = 0;

    switch (e.key) {
      case "j": h.next(); break;
      case "k": h.prev(); break;
      case "Enter":
      case "o": h.open(); break;
      case "u":
      case "Escape": h.back(); break;
      case "/": h.focusSearch(); break;
      case "c": h.compose(); break;
      case "C": h.copyCode(); break;
      case "r": h.reply("reply"); break;
      case "a": h.reply("reply_all"); break;
      case "f": h.reply("forward"); break;
      case "R": h.refresh(); break;
      case "e": h.archive(); break;
      case "#": h.trash?.(); break;
      case "!": h.markSpam?.(); break;
      case "s": h.star(); break;
      case "l": h.labelPicker?.(); break;
      case "I": h.markRead(); break;
      case "U": h.markUnread(); break;
      case ",": h.settings(); break;
      case "?": h.toggleHelp(); break;
      case "g": pendingG = Date.now(); return;
      default: return;
    }
    e.preventDefault();
  };
  window.addEventListener("keydown", onKey);
  return () => window.removeEventListener("keydown", onKey);
}
