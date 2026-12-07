import { describe, expect, it } from "vitest";
import { downloadPercent, parseReleaseNotes } from "./update";
import { handle, onMockEvent } from "./mock";
import type { UpdateState } from "./types";

describe("in-app updater helpers and mock lifecycle", () => {
  it("parses plain-text / markdown release notes safely into structured blocks", () => {
    const blocks = parseReleaseNotes("### Highlights\n- Faster sync\n* Better OTP\nPlain note line\n\n");
    expect(blocks).toEqual([
      { kind: "heading", text: "Highlights" },
      { kind: "bullet", text: "Faster sync" },
      { kind: "bullet", text: "Better OTP" },
      { kind: "text", text: "Plain note line" },
    ]);
  });

  it("computes bounded download percentages", () => {
    expect(downloadPercent(0, null)).toBeNull();
    expect(downloadPercent(0, 0)).toBeNull();
    expect(downloadPercent(0, 1000)).toBe(0);
    expect(downloadPercent(500, 1000)).toBe(50);
    expect(downloadPercent(1500, 1000)).toBe(100);
  });

  it("handles manual check, manual download, dismiss, and auto-download transitions in mock mode", async () => {
    const events: UpdateState[] = [];
    const unsub = onMockEvent("update-state", (u) => events.push(u as UpdateState));
    try {
      // Auto-download OFF: check stops at `available`
      await handle("set_pref", { key: "update_auto_download", value: "0" });
      const avail = (await handle("update_check")) as UpdateState;
      expect(avail.phase).toBe("available");
      expect(avail.version).toBe("0.5.0");
      expect(avail.releaseUrl).toMatch(/^https:\/\/github\.com\/abdallahsaber065\/pulse-mail\/releases\/tag\/v/);

      // Dismiss version keeps Settings state while marking dismissedVersion
      const dismissed = (await handle("update_dismiss", { version: "0.5.0" })) as UpdateState;
      expect(dismissed.dismissedVersion).toBe("0.5.0");

      // Explicit manual download transitions downloading -> ready
      const dl = (await handle("update_download")) as UpdateState;
      expect(dl.phase).toBe("downloading");
      await new Promise((r) => setTimeout(r, 1050));
      const ready = (await handle("update_status")) as UpdateState;
      expect(ready.phase).toBe("ready");
      expect(ready.downloadedBytes).toBe(ready.totalBytes);
      expect(events.some((e) => e.phase === "downloading")).toBe(true);
      expect(events.some((e) => e.phase === "ready")).toBe(true);

      // Install completes cleanly in demo mode
      await handle("update_install");
      const done = (await handle("update_status")) as UpdateState;
      expect(done.phase).toBe("upToDate");
      expect(done.currentVersion).toBe("0.5.0");
    } finally {
      unsub();
      await handle("set_pref", { key: "update_auto_download", value: "1" });
    }
  });
});
