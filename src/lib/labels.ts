import type { Label } from "./types";

/** User-created labels sorted alphabetically by name. */
export function sortUserLabels(labels: Label[]): Label[] {
  return labels
    .filter((l) => l.kind === "user")
    .slice()
    .sort((a, b) => a.name.localeCompare(b.name));
}

/** Case-insensitive label filter on user labels. */
export function filterUserLabels(labels: Label[], query: string): Label[] {
  const sorted = sortUserLabels(labels);
  const q = query.trim().toLowerCase();
  if (!q) return sorted;
  return sorted.filter((l) => l.name.toLowerCase().includes(q));
}

/** True when `query` can be created as a new label without matching an existing one. */
export function canCreateLabel(labels: Label[], query: string): boolean {
  const q = query.trim();
  if (!q) return false;
  return !labels
    .filter((l) => l.kind === "user")
    .some((l) => l.name.toLowerCase() === q.toLowerCase());
}
