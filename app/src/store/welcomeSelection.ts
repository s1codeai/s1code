import { loadStored, writeStored } from "../lib/persisted";
import type { WelcomeImportSelection } from "./types";

const selectionKey = (envId: string) => `welcome-import-selection:${envId}`;

export function restoreImportPaths(paths: string[], saved: WelcomeImportSelection | null) {
  if (!saved) return new Set(paths);
  if (saved.optedOut) return new Set<string>();
  const checked = new Set(saved.keys);
  const known = new Set(saved.knownKeys);
  return new Set(paths.filter(path => checked.has(path) || !known.has(path)));
}

export const saveImportSelection = (envId: string, selection: WelcomeImportSelection | null) =>
  writeStored(selectionKey(envId), JSON.stringify(selection));

export async function readImportSelection(envId: string): Promise<WelcomeImportSelection | null> {
  const raw = await loadStored(selectionKey(envId));
  if (raw === null) return null;
  const value = JSON.parse(raw);
  if (value === null) return null;
  const strings = (list: unknown) => Array.isArray(list) && list.every((key) => typeof key === "string");
  if (!strings(value.keys) || !strings(value.knownKeys) || typeof value.optedOut !== "boolean") {
    throw new Error("Invalid Welcome import selection");
  }
  return { keys: value.keys, knownKeys: value.knownKeys, optedOut: value.optedOut };
}
