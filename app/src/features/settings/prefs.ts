import { signal } from "nsh";
import { loadStored, writeStored } from "../../lib/persisted";
import type { DiffSettingsView, UpdateChannel } from "../../store/types";

export type TimeFormat = "relative" | "12h" | "24h";
export type SendKey = "enter" | "mod-enter";

export type Prefs = {
  onboarding_started_at: string | null;
  onboarding_completed_at: string | null;
  timeFormat: TimeFormat;
  sendKey: SendKey;
  notifyApproval: boolean;
  notifyDone: boolean;
  confirmDelete: boolean;
  diff: DiffSettingsView | null;
  updateChannel: UpdateChannel | null;
};

const storageKey = "prefs";

export const defaultPrefs: Prefs = {
  onboarding_started_at: null,
  onboarding_completed_at: null,
  timeFormat: "relative",
  sendKey: "enter",
  notifyApproval: true,
  notifyDone: false,
  confirmDelete: true,
  diff: null,
  updateChannel: null,
};

const state = signal<Prefs>(defaultPrefs);

export const prefs = () => state();

export function setPref<K extends keyof Prefs>(key: K, value: Prefs[K]) {
  state.update((current) => ({ ...current, [key]: value }));
  return writeStored(storageKey, JSON.stringify(state()));
}

function pick<T>(value: unknown, allowed: readonly T[], fallback: T): T {
  return allowed.includes(value as T) ? (value as T) : fallback;
}

function parseDiff(value: unknown): DiffSettingsView | null {
  if (!value || typeof value !== "object") return null;
  const data = value as Partial<Record<keyof DiffSettingsView, unknown>>;
  const { ignoreWhitespace, filesCollapsed, wrapLines, pullRequestLinksOpenInApp, proactivePanels } = data;
  if (typeof ignoreWhitespace !== "boolean" || typeof filesCollapsed !== "boolean" || typeof wrapLines !== "boolean"
    || typeof pullRequestLinksOpenInApp !== "boolean" || typeof proactivePanels !== "boolean") return null;
  return {
    layout: pick(data.layout, ["stacked", "split"] as const, "stacked"),
    colorScheme: pick(data.colorScheme, ["redGreen", "blueOrange"] as const, "redGreen"),
    ignoreWhitespace, filesCollapsed, wrapLines, pullRequestLinksOpenInApp, proactivePanels,
  };
}

function parsePrefs(raw: string | null): Prefs {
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
  const stamp = (key: "onboarding_started_at" | "onboarding_completed_at") => (typeof data[key] === "string" ? (data[key] as string) : null);
  return {
    onboarding_started_at: stamp("onboarding_started_at"),
    onboarding_completed_at: stamp("onboarding_completed_at"),
    timeFormat: pick(data.timeFormat, ["relative", "12h", "24h"] as const, defaultPrefs.timeFormat),
    sendKey: pick(data.sendKey, ["enter", "mod-enter"] as const, defaultPrefs.sendKey),
    notifyApproval: flag("notifyApproval"),
    notifyDone: flag("notifyDone"),
    confirmDelete: flag("confirmDelete"),
    diff: parseDiff(data.diff),
    updateChannel: data.updateChannel === "stable" || data.updateChannel === "nightly" ? data.updateChannel : null,
  };
}

const hydration = signal<"pending" | "ready" | "failed">("pending");
export const prefsHydration = () => hydration();
let restoring: Promise<boolean> | undefined;

export function restorePrefs(): Promise<boolean> {
  if (!restoring) {
    hydration.set("pending");
    restoring = loadStored(storageKey).then((raw) => {
      state.set(parsePrefs(raw));
      hydration.set("ready");
      return true;
    }).catch(() => {
      hydration.set("failed");
      restoring = undefined;
      return false;
    });
  }
  return restoring;
}

export function startOnboarding(): Promise<void> {
  if (prefs().onboarding_started_at) return Promise.resolve();
  return setPref("onboarding_started_at", new Date().toISOString());
}

let completing: Promise<void> | undefined;
export function completeOnboarding(): Promise<void> {
  if (!completing) completing = persistCompletion().finally(() => { completing = undefined; });
  return completing;
}

async function persistCompletion() {
  if (!(await restorePrefs())) throw new Error("Could not read client preferences");
  if (prefs().onboarding_completed_at) return;
  const at = new Date().toISOString();
  try {
    await setPref("onboarding_completed_at", at);
  } catch (error) {
    if (prefs().onboarding_completed_at === at) state.update((current) => ({ ...current, onboarding_completed_at: null }));
    throw error;
  }
}
