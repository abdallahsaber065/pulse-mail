import { describe, expect, it } from "vitest";
import { formatRecipient, formatRecipients, mergeRecipientChips, parseRecipient, parseRecipients, splitRecipientTokens } from "./recipients";

describe("recipients", () => {
  it("splits comma and semicolon tokens while respecting quoted names", () => {
    const tokens = splitRecipientTokens('"Park, Jules" <jules@brightmill.example>, mira@lumenforge.example; alex@example.com');
    expect(tokens).toEqual([
      '"Park, Jules" <jules@brightmill.example>',
      "mira@lumenforge.example",
      "alex@example.com",
    ]);
  });

  it("parses display name, email, and validity", () => {
    expect(parseRecipient('"Mira Okonkwo" <mira@lumenforge.example>')).toEqual({
      raw: '"Mira Okonkwo" <mira@lumenforge.example>',
      name: "Mira Okonkwo",
      email: "mira@lumenforge.example",
      valid: true,
    });
    expect(parseRecipient("not-an-email")).toEqual({
      raw: "not-an-email",
      name: "not-an-email",
      email: "not-an-email",
      valid: false,
    });
  });

  it("formats and deduplicates chips cleanly", () => {
    const base = parseRecipients("mira@lumenforge.example");
    const merged = mergeRecipientChips(base, '"Mira Okonkwo" <mira@lumenforge.example>, jules@brightmill.example');
    expect(merged).toHaveLength(2);
    expect(formatRecipient({ name: "Jules Park", email: "jules@brightmill.example", raw: "" })).toBe(
      '"Jules Park" <jules@brightmill.example>',
    );
    expect(formatRecipients(merged)).toBe("mira@lumenforge.example, jules@brightmill.example");
  });
});
