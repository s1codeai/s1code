import { firstRunWorkspace } from "../../store/onboarding";
import type { FirstRunView } from "../../store/types";
import { signal } from "nsh";
import { loadStored, writeStored } from "../../lib/persisted";

export type TimeFormat = "relative" | "12h" | "24h";
export type SendKey = "enter" | "mod-enter";

export type Prefs = {
  onboarding_completed_at: string | null;
  timeFormat: TimeFormat;
  sendKey: SendKey;
  notifyApproval: boolean;
  notifyDone: boolean;
  confirmArchive: boolean;
  confirmDelete: boolean;
};

const storageKey = "prefs";

export const defaultPrefs: Prefs = {
  onboarding_completed_at: null,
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
  return writeStored(storageKey, JSON.stringify(state()));
}

function pick<T>(value: unknown, allowed: readonly T[], fallback: T): T {
  return allowed.includes(value as T) ? (value as T) : fallback;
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
  return {
    onboarding_completed_at: typeof data.onboarding_completed_at === "string" ? data.onboarding_completed_at : null,
    timeFormat: pick(data.timeFormat, ["relative", "12h", "24h"] as const, defaultPrefs.timeFormat),
    sendKey: pick(data.sendKey, ["enter", "mod-enter"] as const, defaultPrefs.sendKey),
    notifyApproval: flag("notifyApproval"),
    notifyDone: flag("notifyDone"),
    confirmArchive: flag("confirmArchive"),
    confirmDelete: flag("confirmDelete"),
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

export function firstRunDecision(): FirstRunView {
  if (hydration() !== "ready") return { decision: "pending", persistCompletion: false };
  if (prefs().onboarding_completed_at) return { decision: "app", persistCompletion: false };
  return firstRunWorkspace();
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

export async function resolveFirstRun() {
  const gate = firstRunDecision();
  if (gate.persistCompletion) await completeOnboarding();
  return gate.decision;
}
