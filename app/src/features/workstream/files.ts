import type { ShelfFilter } from "../../shared/projectPanel";
import { pathKind } from "../../store/assets";
import type { PreviewKind, WorkstreamFileView } from "../../store/types";

export type PictureKind = Extract<PreviewKind, "html" | "image" | "video">;

export function pictureKind(path: string): PictureKind | undefined {
  const kind = pathKind(path);
  return kind === "html" || kind === "image" || kind === "video" ? kind : undefined;
}

const isPictured = (file: WorkstreamFileView) => !file.folder && pictureKind(file.path) !== undefined;
export const parentOf = (path: string) => path.slice(0, Math.max(0, path.lastIndexOf("/")));

const byName = (a: WorkstreamFileView, b: WorkstreamFileView) => a.path.localeCompare(b.path, undefined, { numeric: true });
const rank = (file: WorkstreamFileView) => (file.pinned ? 0 : 2) + (file.folder ? 0 : 1);

export function inPairs<T>(items: readonly T[]): T[][] {
  return Array.from({ length: Math.ceil(items.length / 2) }, (_, row) => items.slice(row * 2, row * 2 + 2));
}

export type Shelf = { pages: WorkstreamFileView[]; rows: WorkstreamFileView[] };

export function shelfOf(files: WorkstreamFileView[], folder: string, query: string): Shelf {
  const needle = query.trim().toLowerCase();
  if (needle) return { pages: [], rows: files.filter((file) => file.path.toLowerCase().includes(needle)).sort(byName) };
  const here = files.filter((file) => parentOf(file.path) === folder);
  const pages = here.filter(isPictured).sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.modifiedAt - a.modifiedAt);
  return { pages, rows: here.filter((file) => !isPictured(file)).sort((a, b) => rank(a) - rank(b) || byName(a, b)) };
}

export type ShelfPart = "pinned" | "made" | "reference";
export const shelfParts: ShelfPart[] = ["pinned", "made", "reference"];

const shownIn: Record<ShelfFilter, readonly ShelfPart[]> = { all: shelfParts, known: [], made: ["made"], reference: ["reference"] };

const madeOr = (file: WorkstreamFileView): ShelfPart => (file.byUser ? "reference" : "made");

export function shelvesOf(files: WorkstreamFileView[], filter: ShelfFilter): { part: ShelfPart; shelf: Shelf }[] {
  const top = files.filter((file) => parentOf(file.path) === "");
  const partOf = (file: WorkstreamFileView) => (file.pinned && filter === "all" ? "pinned" : madeOr(file));
  return shownIn[filter]
    .map((part) => ({ part, shelf: shelfOf(top.filter((file) => partOf(file) === part), "", "") }))
    .filter(({ shelf }) => shelf.pages.length + shelf.rows.length > 0);
}

export function besides(files: WorkstreamFileView[], path: string): WorkstreamFileView[] {
  const folder = parentOf(path);
  const shelves = folder ? [shelfOf(files, folder, "")] : shelvesOf(files, "all").map(({ shelf }) => shelf);
  return shelves.flatMap(({ pages, rows }) => [...pages, ...rows]).filter((file) => !file.folder);
}

export const crumbs = (folder: string) => folder.split("/").map((name, index, all) => ({ name, path: all.slice(0, index + 1).join("/") }));

export function freeName(taken: ReadonlySet<string>, wanted: string): string {
  if (!taken.has(wanted)) return wanted;
  for (let count = 2; ; count++) if (!taken.has(`${wanted} ${count}`)) return `${wanted} ${count}`;
}
