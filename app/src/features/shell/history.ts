import type { ReviewScope } from "../../store/types";
import { reviewEntryKey, type ReviewEntry } from "../forge/targets";

export type Place = { kind: "thread"; envId: string; threadId: string } | { kind: "new"; session: string | null } | { kind: "forge"; page: ReviewScope; opened?: { entry: ReviewEntry; followed: boolean } | null };

export type History = { entries: Place[]; index: number };

const limit = 100;

export const emptyHistory: History = { entries: [], index: -1 };

const openedKey = (place: Extract<Place, { kind: "forge" }>) => place.opened ? reviewEntryKey(place.opened.entry) : null;

function samePlace(a: Place, b: Place): boolean {
  if (a.kind === "new") return b.kind === "new" && a.session === b.session;
  if (a.kind === "forge") return b.kind === "forge" && a.page === b.page && openedKey(a) === openedKey(b);
  return b.kind === "thread" && a.envId === b.envId && a.threadId === b.threadId;
}

export function current(history: History): Place | null {
  return history.entries[history.index] ?? null;
}

export function push(history: History, place: Place): History {
  const now = current(history);
  if (now && samePlace(now, place)) return history;
  if (now?.kind === "forge" && place.kind === "forge" && (!place.opened?.followed || openedKey(now) === openedKey(place))) {
    const entries = [...history.entries];
    entries[history.index] = place;
    return { ...history, entries };
  }
  const entries = [...history.entries.slice(0, history.index + 1), place].slice(-limit);
  return { entries, index: entries.length - 1 };
}

function step(history: History, exists: (place: Place) => boolean, direction: 1 | -1): History | null {
  for (let index = history.index + direction; index >= 0 && index < history.entries.length; index += direction) {
    const place = history.entries[index];
    if (place && exists(place)) return { entries: history.entries, index };
  }
  return null;
}

export const back = (history: History, exists: (place: Place) => boolean) => step(history, exists, -1);
export const forward = (history: History, exists: (place: Place) => boolean) => step(history, exists, 1);
export const canGoBack = (history: History, exists: (place: Place) => boolean) => back(history, exists) !== null;
export const canGoForward = (history: History, exists: (place: Place) => boolean) => forward(history, exists) !== null;
