import { createSignal } from "solid-js";
import { snack } from "../components/Snackbar";
import { api } from "./api";
import { draftFrom, draftFromMessage, emptyDraft, hasContent, withSignature } from "./compose";
import type { Account, Draft, Message, SendResult } from "./types";

export interface ComposeState {
  key: number;
  title: string;
  initial: Draft;
  accountId: number | null;
  canPick: boolean;
  startMaximized?: boolean;
}

export interface ComposeControllerDeps {
  accounts(): Account[];
  accountView(): number | null;
  selectedAccount(): number | null;
}

export function createComposeController(d: ComposeControllerDeps) {
  const [compose, setCompose] = createSignal<ComposeState | null>(null);
  let composeKey = 0;
  const sends = new Map<number, { draft: Draft; accountId: number | null; title: string }>();

  const defaultAccount = () => d.accountView() ?? d.selectedAccount() ?? d.accounts()[0]?.id ?? null;

  const openCompose = (initial: Draft, title: string, accountId: number | null, canPick: boolean, startMaximized?: boolean) => {
    if (compose()) {
      snack("Finish or close the message you're writing first.");
      return;
    }
    setCompose({ key: ++composeKey, title, initial, accountId, canPick, startMaximized });
  };

  const signed = (draft: Draft, acct: number | null) =>
    withSignature(draft, (d.accounts().find((a) => a.id === acct) ?? d.accounts()[0])?.signature ?? "");

  const newMessage = (initial: Draft = emptyDraft()) =>
    openCompose(signed(initial, defaultAccount()), "New message", defaultAccount(), true);

  const answer = async (m: Message, mode: "reply" | "reply_all" | "forward") => {
    if (compose()) return snack("Finish or close the message you're writing first.");
    const acct = d.selectedAccount();
    try {
      const init = await api.composeContext(m.id, mode, acct);
      openCompose(
        signed(draftFrom(init, mode), acct),
        mode === "forward" ? "Forward" : mode === "reply_all" ? "Reply all" : "Reply",
        acct,
        false,
      );
    } catch (e) {
      snack((e as Error).message);
    }
  };

  const editDraftMessage = (m: Message, accountId: number | null) => {
    openCompose(draftFromMessage(m), "Edit draft", accountId, false);
  };

  const sendDraft = async (draft: Draft, accountId: number | null) => {
    const c = compose();
    setCompose(null);
    try {
      const s = await api.sendMessage(draft, accountId);
      const kept = { draft: { ...draft, draftId: s.draftId }, accountId, title: c?.title ?? "New message" };
      sends.set(s.sendId, kept);
      if (s.delaySecs > 0)
        snack(`Sending in ${s.delaySecs}s…`, {
          duration: s.delaySecs * 1000,
          action: {
            label: "Undo",
            run: () =>
              void api.cancelSend(s.sendId).then((undone) => {
                if (!undone) return snack("Already sent");
                sends.delete(s.sendId);
                setCompose({ key: ++composeKey, title: kept.title, initial: kept.draft, accountId, canPick: false });
                snack("Sending undone");
              }),
          },
        });
      else snack("Sending…");
    } catch (e) {
      setCompose({ key: ++composeKey, title: c?.title ?? "New message", initial: draft, accountId, canPick: c?.canPick ?? false });
      snack((e as Error).message);
    }
  };

  const closeCompose = (_d: Draft, _a: number | null, saved: boolean) => {
    setCompose(null);
    if (saved) snack("Saved to Drafts");
  };

  const discardCompose = async (draft: Draft, accountId: number | null) => {
    setCompose(null);
    if (draft.draftId) {
      try {
        await api.deleteDraft(draft.draftId, accountId);
      } catch (e) {
        return snack((e as Error).message);
      }
    }
    if (draft.draftId || hasContent(draft)) snack("Draft discarded");
  };

  const quickSend = async (m: Message, text: string, mode: "reply" | "reply_all") => {
    const acct = d.selectedAccount();
    try {
      const init = await api.composeContext(m.id, mode, acct);
      const draft = signed(draftFrom(init, mode), acct);
      draft.body = text;
      draft.html = `<p>${text.replace(/\n/g, "<br>")}</p>`;
      await sendDraft(draft, acct);
    } catch (e) {
      snack((e as Error).message);
    }
  };

  const handleSendResult = (r: SendResult) => {
    const kept = sends.get(r.sendId);
    sends.delete(r.sendId);
    if (r.status === "sent") snack("Message sent");
    else
      snack(`Couldn't send. ${r.message ?? ""} It's saved in Drafts.`, {
        action: kept ? { label: "Open", run: () => openCompose(kept.draft, kept.title, kept.accountId, false) } : undefined,
      });
  };

  return {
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
  };
}
