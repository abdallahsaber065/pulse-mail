import { describe, expect, it } from "vitest";
import { canCreateLabel, filterUserLabels, sortUserLabels } from "./labels";
import type { Label } from "./types";

const SAMPLE: Label[] = [
  { id: "INBOX", name: "INBOX", kind: "system", unread: 2, total: 8 },
  { id: "Label_2", name: "Receipts", kind: "user", unread: 1, total: 3 },
  { id: "Label_1", name: "Clients", kind: "user", unread: 0, total: 5 },
  { id: "Label_3", name: "Finance / Taxes", kind: "user", unread: 0, total: 1 },
];

describe("user labels helpers", () => {
  it("filters to user labels and sorts alphabetically", () => {
    expect(sortUserLabels(SAMPLE).map((l) => l.name)).toEqual([
      "Clients",
      "Finance / Taxes",
      "Receipts",
    ]);
  });

  it("matches case-insensitively when filtering", () => {
    expect(filterUserLabels(SAMPLE, "tax").map((l) => l.id)).toEqual(["Label_3"]);
    expect(filterUserLabels(SAMPLE, "   ").length).toBe(3);
  });

  it("prevents duplicate label creation ignoring case and whitespace", () => {
    expect(canCreateLabel(SAMPLE, "  ")).toBe(false);
    expect(canCreateLabel(SAMPLE, "clients")).toBe(false);
    expect(canCreateLabel(SAMPLE, "  Receipts  ")).toBe(false);
    expect(canCreateLabel(SAMPLE, "Projects")).toBe(true);
  });
});
