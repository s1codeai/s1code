import { signal } from "nsh";
import { devicePreference, json } from "../../lib/persisted";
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

function parseDiff(raw: unknown): DiffSettingsView | null | undefined {
  if (raw === null) return null;
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return undefined;
  const data = { proactivePanels: false, pullRequestLinksOpenInApp: true, ...raw } as Partial<DiffSettingsView>;
  if ((data.layout !== "stacked" && data.layout !== "split")
    || (data.colorScheme !== "redGreen" && data.colorScheme !== "blueOrange")
    || typeof data.ignoreWhitespace !== "boolean" || typeof data.filesCollapsed !== "boolean"
    || typeof data.wrapLines !== "boolean" || typeof data.pullRequestLinksOpenInApp !== "boolean"
    || typeof data.proactivePanels !== "boolean") return undefined;
  return data as DiffSettingsView;
}

function parsePrefs(raw: unknown): Prefs | undefined {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return undefined;
  const data = { ...defaultPrefs, ...raw };
  const diff = parseDiff(data.diff);
  if (diff === undefined || typeof data.confirmDelete !== "boolean"
    || typeof data.notifyApproval !== "boolean" || typeof data.notifyDone !== "boolean"
    || (data.onboarding_started_at !== null && typeof data.onboarding_started_at !== "string")
    || (data.onboarding_completed_at !== null && typeof data.onboarding_completed_at !== "string")
    || (data.timeFormat !== "relative" && data.timeFormat !== "12h" && data.timeFormat !== "24h")
    || (data.sendKey !== "enter" && data.sendKey !== "mod-enter")
    || (data.updateChannel !== null && data.updateChannel !== "stable" && data.updateChannel !== "nightly")) return undefined;
  return { ...data, diff };
}

const state = devicePreference(storageKey, defaultPrefs, json<Prefs>(parsePrefs), { separate: true });
export const prefs = () => state();
export const updatePrefs = state.update;

export function setPref<K extends keyof Prefs>(key: K, value: Prefs[K]) {
  return updatePrefs((current) => ({ ...current, [key]: value }));
}

const hydration = signal<"pending" | "ready" | "failed">("pending");
export const prefsHydration = () => hydration();
let restoring: Promise<boolean> | undefined;

export function restorePrefs(): Promise<boolean> {
  if (!restoring) {
    hydration.set("pending");
    restoring = state.restore().then(() => {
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
  await setPref("onboarding_completed_at", new Date().toISOString());
}
