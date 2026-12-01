export function renamed(draft: string, before: string): string | null {
  const next = (draft.split("\n")[0] ?? "").trim();
  return next && next !== before.trim() ? next : null;
}
