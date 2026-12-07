export interface RecipientChip {
  raw: string;
  name: string;
  email: string;
  valid: boolean;
}

const EMAIL_RE = /^[^\s@<>]+@[^\s@<>]+\.[^\s@<>]+$/;

/**
 * Split a comma/semicolon-separated address header while respecting quoted
 * display names like `"Park, Jules" <jules@brightmill.example>`.
 */
export function splitRecipientTokens(input: string): string[] {
  const tokens: string[] = [];
  let cur = "";
  let inQuotes = false;
  let inAngles = false;
  for (let i = 0; i < input.length; i++) {
    const ch = input[i];
    if (ch === '"' && input[i - 1] !== "\\") {
      inQuotes = !inQuotes;
      cur += ch;
    } else if (ch === "<" && !inQuotes) {
      inAngles = true;
      cur += ch;
    } else if (ch === ">" && !inQuotes) {
      inAngles = false;
      cur += ch;
    } else if ((ch === "," || ch === ";") && !inQuotes && !inAngles) {
      const trimmed = cur.trim();
      if (trimmed) tokens.push(trimmed);
      cur = "";
    } else {
      cur += ch;
    }
  }
  const tail = cur.trim();
  if (tail) tokens.push(tail);
  return tokens;
}

export function parseRecipient(token: string): RecipientChip {
  const trimmed = token.trim();
  const angle = trimmed.match(/^(.*?)\s*<([^<>]+)>$/);
  if (angle) {
    const name = angle[1].trim().replace(/^"(.*)"$/, "$1").replace(/\\"/g, '"').trim();
    const email = angle[2].trim();
    return {
      raw: trimmed,
      name: name || email,
      email,
      valid: EMAIL_RE.test(email),
    };
  }
  const email = trimmed.replace(/^"+|"+$/g, "").trim();
  return {
    raw: trimmed,
    name: email,
    email,
    valid: EMAIL_RE.test(email),
  };
}

export function parseRecipients(input: string): RecipientChip[] {
  return splitRecipientTokens(input).map(parseRecipient);
}

export function formatRecipient(chip: Pick<RecipientChip, "name" | "email" | "raw">): string {
  if (!chip.email) return chip.raw;
  if (chip.name && chip.name.toLowerCase() !== chip.email.toLowerCase()) {
    const escaped = chip.name.replace(/"/g, '\\"');
    return `"${escaped}" <${chip.email}>`;
  }
  return chip.email;
}

export function formatRecipients(chips: RecipientChip[]): string {
  return chips.map(formatRecipient).join(", ");
}

export function mergeRecipientChips(existing: RecipientChip[], incoming: string): RecipientChip[] {
  const next = [...existing];
  const seen = new Set(existing.map((c) => c.email.toLowerCase()));
  for (const chip of parseRecipients(incoming)) {
    const key = chip.email.toLowerCase();
    if (!seen.has(key)) {
      seen.add(key);
      next.push(chip);
    }
  }
  return next;
}
