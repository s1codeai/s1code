import { signal } from "nsh";

export type RenamePlace = "title" | "row" | "settings" | "panel";

const renameTarget = signal<{ id: string; place: RenamePlace } | null>(null);

export function renamingId(place: RenamePlace): string | undefined {
  const target = renameTarget();
  return target?.place === place ? target.id : undefined;
}

export const isRenaming = (id: string, place: RenamePlace) => renamingId(place) === id;

export const startRename = (id: string, place: RenamePlace) => renameTarget.set({ id, place });
export const endRename = () => renameTarget.set(null);

export function renamed(draft: string, before: string): string | null {
  const next = (draft.split("\n")[0] ?? "").trim();
  return next && next !== before.trim() ? next : null;
}
