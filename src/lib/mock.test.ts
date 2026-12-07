import { describe, expect, it } from "vitest";
import { DEMO, DEMO_COMPOSE, handle } from "./mock";
import type { Label, ThreadRow } from "./types";

describe("demo mailbox", () => {
  it("seeds an inbox with unread mail, labels, and an OTP thread", async () => {
    const labels = (await handle("list_labels")) as Label[];
    const inbox = (await handle("list_threads", { labelId: "INBOX" })) as ThreadRow[];
    const clients = (await handle("list_threads", { labelId: "Label_1" })) as ThreadRow[];
    const otp = inbox.find((t) => t.threadId === DEMO.otpThreadId);

    expect(otp?.otpCode).toBe(DEMO.otpCode);
    expect(otp?.fromName).toBe(DEMO.otpFrom);
    expect(otp?.fromEmail).toMatch(/\.example$/);
    expect(inbox.some((t) => t.unread)).toBe(true);
    expect(labels.find((l) => l.id === "INBOX")?.unread).toBeGreaterThan(0);
    expect(labels.find((l) => l.name === "Clients")).toBeTruthy();
    expect(labels.find((l) => l.name === "Receipts")).toBeTruthy();
    expect(clients.length).toBeGreaterThan(0);
    expect(inbox.every((t) => !/@gmail\.com|github\.com|instagram\.com|amazon\./i.test(t.fromEmail))).toBe(true);
  });

  it("finds the OTP mail with local search", async () => {
    const rows = (await handle("search", { query: "northwind" })) as ThreadRow[];
    expect(rows.some((t) => t.otpCode === DEMO.otpCode)).toBe(true);
  });

  it("keeps the compose demo draft on fictional addresses", () => {
    expect(DEMO_COMPOSE.to).toMatch(/\.example$/);
    expect(DEMO_COMPOSE.cc).toMatch(/\.example$/);
    expect(DEMO_COMPOSE.body).toMatch(/mock mailbox/i);
  });

  it("supports creating labels, trashing/restoring, and multi-message threads", async () => {
    const created = (await handle("create_label", { name: "Sprint" })) as Label;
    expect(created.name).toBe("Sprint");
    expect(created.id).toMatch(/^Label_/);

    await handle("modify_thread", { threadId: "t0", add: [created.id], remove: [] });
    const inSprint = (await handle("list_threads", { labelId: created.id })) as ThreadRow[];
    expect(inSprint.some((t) => t.threadId === "t0")).toBe(true);

    // Move to TRASH and restore to INBOX
    await handle("modify_thread", { threadId: "t0", add: ["TRASH"], remove: ["INBOX"] });
    const trashed = (await handle("list_threads", { labelId: "TRASH" })) as ThreadRow[];
    expect(trashed.some((t) => t.threadId === "t0")).toBe(true);
    await handle("modify_thread", { threadId: "t0", add: ["INBOX"], remove: ["TRASH"] });
    const inbox = (await handle("list_threads", { labelId: "INBOX" })) as ThreadRow[];
    expect(inbox.some((t) => t.threadId === "t0")).toBe(true);

    // Jules Park (t3) has 3 messages
    const jules = (await handle("get_thread", { threadId: "t3" })) as { id: string }[];
    expect(jules.length).toBe(3);
  });

  it("supports modify_threads_batch and defaults otp_mark_read to enabled", async () => {
    const before = (await handle("get_status")) as { prefs: { otp_mark_read: string } };
    expect(before.prefs.otp_mark_read).toBe("1");

    await handle("set_pref", { key: "otp_mark_read", value: "0" });
    const disabled = (await handle("get_status")) as { prefs: { otp_mark_read: string } };
    expect(disabled.prefs.otp_mark_read).toBe("0");
    await handle("set_pref", { key: "otp_mark_read", value: "1" });

    await handle("modify_threads_batch", {
      items: [
        { accountId: 1, threadId: "t1" },
        { accountId: 1, threadId: "t2" },
      ],
      add: ["STARRED"],
      remove: ["UNREAD"],
    });
    const inbox = (await handle("list_threads", { labelId: "INBOX" })) as ThreadRow[];
    const t1 = inbox.find((t) => t.threadId === "t1");
    const t2 = inbox.find((t) => t.threadId === "t2");
    expect(t1?.starred).toBe(true);
    expect(t1?.unread).toBe(false);
    expect(t2?.starred).toBe(true);
    expect(t2?.unread).toBe(false);
  });
});
