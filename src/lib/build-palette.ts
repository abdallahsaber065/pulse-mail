import { batch } from "solid-js";
import type { IconName } from "../components/Icon";
import { CATEGORY_TABS } from "../components/InboxTabs";
import { labelName } from "./format";
import type { Command } from "./palette";
import { prefs as uiPrefs } from "./prefs";
import { theme } from "./theme";
import type { Account, Category, Label, Message, UpdateState } from "./types";

export interface PaletteThreadRef {
  threadId: string;
  unread: boolean;
  starred: boolean;
  important: boolean;
  accountId: number | null;
  subject?: string;
}

export interface PaletteDeps {
  current(): PaletteThreadRef | undefined;
  selected(): string | null;
  messages(): Message[];
  label(): string;
  labels(): Label[];
  inInbox(): boolean;
  inUserLabel(): boolean;
  activeUserLabelName(): string;
  tabsOn(): boolean;
  category(): Category | null;
  accounts(): Account[];
  collapsed(): boolean;
  updateState?(): UpdateState | null;
  archive(t: PaletteThreadRef): void;
  restoreToInbox(t: PaletteThreadRef): void;
  notSpam(t: PaletteThreadRef): void;
  openLabelPicker(t: PaletteThreadRef): void;
  toggleStar(t: PaletteThreadRef): void;
  setRead(t: PaletteThreadRef, read: boolean): void;
  copyCode(code: string, target?: PaletteThreadRef): void;
  setSelected(id: string | null): void;
  setCategory(c: Category | null): void;
  setAccountView(id: number | null): void;
  moveToTab(t: PaletteThreadRef, c: Category): void;
  goto(id: string): void;
  setOnboarding(v: { mode: "first" | "add" }): void;
  newMessage(): void;
  answer(m: Message, mode: "reply" | "reply_all" | "forward"): void;
  syncNow(): void;
  focusSearch(): void;
  toggleCollapsed(): void;
  openSettings(): void;
  openHelp(): void;
  checkUpdates?(): void;
  downloadUpdate?(): void;
  installUpdate?(): void;
  openUpdateDialog?(): void;
}

export function buildPaletteCommands(d: PaletteDeps): Command[] {
  const cmds: Command[] = [];
  const t = d.current();
  const add = (c: Omit<Command, "id"> & { id?: string }) =>
    cmds.push({ id: c.id ?? `${c.group}:${c.title}`, ...c });

  if (t) {
    if (d.label() === "TRASH")
      add({ group: "Conversation", title: "Move to Inbox", icon: "unarchive", run: () => d.restoreToInbox(t) });
    else if (d.label() === "SPAM")
      add({ group: "Conversation", title: "Not spam", icon: "checkCircle", run: () => d.notSpam(t) });
    else if (d.inInbox() || d.inUserLabel())
      add({
        group: "Conversation",
        title: d.inUserLabel() ? `Remove "${d.activeUserLabelName()}"` : "Archive",
        icon: "archive",
        keys: "e",
        run: () => d.archive(t),
      });
    add({ group: "Conversation", title: "Apply labels", icon: "label", keys: "l", words: "label tag move", run: () => d.openLabelPicker(t) });
    add({ group: "Conversation", title: t.starred ? "Remove star" : "Star", icon: "star", keys: "s", run: () => d.toggleStar(t) });
    add({
      group: "Conversation",
      title: t.unread ? "Mark as read" : "Mark as unread",
      icon: t.unread ? "markRead" : "markUnread",
      keys: t.unread ? "Shift+I" : "Shift+U",
      run: () => d.setRead(t, t.unread),
    });
    const code = [...d.messages()].reverse().find((m) => m.otpCode)?.otpCode;
    if (code) add({ group: "Conversation", title: "Copy verification code", icon: "copy", keys: "Shift+C", words: "otp", run: () => d.copyCode(code, t) });
    if (d.selected()) add({ group: "Conversation", title: "Back to list", icon: "back", keys: "u", run: () => d.setSelected(null) });
    if (d.tabsOn())
      for (const c of CATEGORY_TABS)
        if (c.id !== d.category())
          add({ group: "Conversation", title: `Move to ${c.name}`, icon: c.icon, words: "tab category move", run: () => d.moveToTab(t, c.id) });
  }

  if (d.tabsOn()) {
    add({ group: "Go to", title: "All tab", icon: "allInbox", words: "tab category all inbox", run: () => batch(() => (d.setCategory(null), d.setSelected(null))) });
    for (const c of CATEGORY_TABS)
      add({ group: "Go to", title: `${c.name} tab`, icon: c.icon, words: "tab category inbox", run: () => batch(() => (d.setCategory(c.id), d.setSelected(null))) });
  }

  const system: [string, string, IconName][] = [
    ["INBOX", "Inbox", "inbox"],
    ["STARRED", "Starred", "star"],
    ["IMPORTANT", "Important", "important"],
    ["SENT", "Sent", "send"],
    ["DRAFT", "Drafts", "draft"],
    ["SPAM", "Spam", "spam"],
    ["TRASH", "Trash", "trash"],
  ];
  for (const [id, name, icon] of system) add({ group: "Go to", title: name, icon, words: "go open folder", run: () => d.goto(id) });
  for (const l of d.labels())
    if (l.kind === "user") add({ group: "Go to", title: labelName(l.id, l.name), icon: "label", hint: "Label", words: "label", run: () => d.goto(l.id) });

  if (d.accounts().length > 1) {
    add({ group: "Accounts", title: "All inboxes", icon: "allInbox", keys: "Ctrl+0", words: "unified switch", run: () => batch(() => (d.setAccountView(null), d.setSelected(null))) });
    d.accounts().forEach((a, idx) =>
      add({
        group: "Accounts",
        title: a.email,
        icon: "person",
        keys: idx < 9 ? `Ctrl+${idx + 1}` : undefined,
        hint: a.unread ? `${a.unread} unread` : undefined,
        words: "switch account",
        run: () => batch(() => (d.setAccountView(a.id), d.setSelected(null))),
      }),
    );
  }
  add({ group: "Accounts", title: "Add another account", icon: "add", words: "sign in google", run: () => d.setOnboarding({ mode: "add" }) });
  add({ group: "Actions", title: "Compose", icon: "pencil", keys: "c", words: "new write email message", run: () => d.newMessage() });
  if (d.selected() && d.messages().length) {
    const last = d.messages()[d.messages().length - 1];
    add({ group: "Conversation", title: "Reply", icon: "reply", keys: "r", run: () => d.answer(last, "reply") });
    add({ group: "Conversation", title: "Reply all", icon: "replyAll", keys: "a", run: () => d.answer(last, "reply_all") });
    add({ group: "Conversation", title: "Forward", icon: "forward", keys: "f", run: () => d.answer(last, "forward") });
  }
  add({ group: "Actions", title: "Check mail now", icon: "refresh", keys: "Shift+R", words: "sync refresh", run: () => d.syncNow() });
  add({ group: "Actions", title: "Search mail", icon: "search", keys: "/", run: () => d.focusSearch() });
  add({ group: "Layout", title: "Open emails: side pane", icon: "splitRight", words: "reading pane split right list", run: () => uiPrefs.setPane("right") });
  add({ group: "Layout", title: "Open emails: below list", icon: "splitBottom", words: "reading pane split bottom", run: () => uiPrefs.setPane("bottom") });
  add({ group: "Layout", title: "Open emails: full view", icon: "noSplit", words: "reading pane full page no split gmail", run: () => uiPrefs.setPane("full") });
  add({ group: "Layout", title: d.collapsed() ? "Expand sidebar" : "Collapse sidebar", icon: "menu", run: () => d.toggleCollapsed() });
  add({ group: "Appearance", title: "Theme: system", icon: "auto", words: "dark light", run: () => theme.set("system") });
  add({ group: "Appearance", title: "Theme: light", icon: "sun", run: () => theme.set("light") });
  add({ group: "Appearance", title: "Theme: dark", icon: "moon", run: () => theme.set("dark") });
  const upd = d.updateState?.();
  if (upd?.phase === "ready" && upd.version && d.installUpdate) {
    add({ group: "App", title: `Restart & install Pulse Mail v${upd.version}`, icon: "refresh", words: "update upgrade version", run: () => d.installUpdate!() });
  } else if (upd?.phase === "available" && upd.version && d.downloadUpdate) {
    add({ group: "App", title: `Download Pulse Mail v${upd.version}`, icon: "download", words: "update upgrade version", run: () => d.downloadUpdate!() });
  } else if (upd?.phase === "downloading" && d.openUpdateDialog) {
    add({ group: "App", title: "View update download progress", icon: "cloudDownload", words: "update upgrade version", run: () => d.openUpdateDialog!() });
  }
  if (d.checkUpdates) {
    add({ group: "App", title: "Check for updates", icon: "cloudDownload", words: "update upgrade version release", run: () => d.checkUpdates!() });
  }
  add({ group: "App", title: "Settings", icon: "settings", keys: ",", words: "preferences options", run: () => d.openSettings() });
  add({ group: "App", title: "Keyboard shortcuts", icon: "keyboard", keys: "?", words: "help", run: () => d.openHelp() });
  return cmds;
}
