export interface NoteBlock {
  kind: "heading" | "bullet" | "text";
  text: string;
}

/** Parse plain-text / Keep-a-Changelog release notes safely (never innerHTML). */
export function parseReleaseNotes(raw: string): NoteBlock[] {
  const blocks: NoteBlock[] = [];
  for (const rawLine of raw.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line) continue;
    if (/^#{1,4}\s+/.test(line)) {
      blocks.push({ kind: "heading", text: line.replace(/^#{1,4}\s+/, "") });
    } else if (/^[-*•]\s+/.test(line)) {
      blocks.push({ kind: "bullet", text: line.replace(/^[-*•]\s+/, "") });
    } else {
      blocks.push({ kind: "text", text: line });
    }
  }
  return blocks;
}

export function downloadPercent(downloaded: number, total: number | null): number | null {
  if (!total || total <= 0) return null;
  return Math.min(100, Math.max(0, Math.round((downloaded / total) * 100)));
}
