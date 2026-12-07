import { signal } from "nsh";

export type RenamePlace = "title" | "row" | "settings";

const renameTarget = signal<{ id: string; place: RenamePlace } | null>(null);

export function isRenaming(id: string, place: RenamePlace): boolean {
  const target = renameTarget();
  return target !== null && target.id === id && target.place === place;
}

export const startRename = (id: string, place: RenamePlace) => renameTarget.set({ id, place });
export const endRename = () => renameTarget.set(null);

export function renamed(draft: string, before: string): string | null {
  const next = (draft.split("\n")[0] ?? "").trim();
  return next && next !== before.trim() ? next : null;
}
