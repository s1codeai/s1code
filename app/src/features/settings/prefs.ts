import { signal, Storage } from "nsh";

export type TimeFormat = "relative" | "12h" | "24h";
export type SendKey = "enter" | "mod-enter";

export type Prefs = {
  timeFormat: TimeFormat;
  sendKey: SendKey;
  notifyApproval: boolean;
  notifyDone: boolean;
  confirmArchive: boolean;
  confirmDelete: boolean;
};

const storageKey = "prefs";

export const defaultPrefs: Prefs = {
  timeFormat: "relative",
  sendKey: "enter",
  notifyApproval: true,
  notifyDone: false,
  confirmArchive: false,
  confirmDelete: true,
};

const state = signal<Prefs>(defaultPrefs);

export const prefs = () => state();

export function setPref<K extends keyof Prefs>(key: K, value: Prefs[K]) {
  state.update((current) => ({ ...current, [key]: value }));
  Storage.setItem(storageKey, JSON.stringify(state())).catch((error) => console.log(`[s1] prefs save failed ${String(error)}`));
}

function pick<T>(value: unknown, allowed: readonly T[], fallback: T): T {
  return allowed.includes(value as T) ? (value as T) : fallback;
}

export function parsePrefs(raw: string | null): Prefs {
  if (!raw) return defaultPrefs;
  let data: Record<string, unknown>;
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") return defaultPrefs;
    data = parsed as Record<string, unknown>;
  } catch {
    return defaultPrefs;
  }
  const flag = (key: keyof Prefs) => (typeof data[key] === "boolean" ? (data[key] as boolean) : (defaultPrefs[key] as boolean));
  return {
    timeFormat: pick(data.timeFormat, ["relative", "12h", "24h"] as const, defaultPrefs.timeFormat),
    sendKey: pick(data.sendKey, ["enter", "mod-enter"] as const, defaultPrefs.sendKey),
    notifyApproval: flag("notifyApproval"),
    notifyDone: flag("notifyDone"),
    confirmArchive: flag("confirmArchive"),
    confirmDelete: flag("confirmDelete"),
  };
}

export async function restorePrefs() {
  const raw = await Storage.getItem(storageKey).catch(() => null);
  state.set(parsePrefs(raw));
}
