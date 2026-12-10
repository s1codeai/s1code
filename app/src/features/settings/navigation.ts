import { batch, effect, signal, type ViewRef } from "nsh";
import { settingsTarget, setProjectSettingsTarget, setSettingsTarget } from "../environments/target";
import { openAutomationsSettings, setSettingsOpen, setSettingsPage, type AutomationsFocus, type SettingsPage } from "../../shared/dialogs";
import type { SettingEntry } from "./rows";

export const query = signal("");
export const narrowNav = signal(true);
export const targetRow = signal<string | null>(null);
export const returnFocus = signal<string | null>(null);
let origin: { id: string; query: string } | null = null;

export function updateSearch(value: string) {
  returnFocus.set(null);
  targetRow.set(null);
  query.set(value);
}

export function openSetting(page: SettingsPage, row?: string, from?: string) {
  if (from) origin = { id: from, query: row ? query() : "" };
  returnFocus.set(null);
  narrowNav.set(false);
  targetRow.set(row ?? null);
  query.set("");
  setSettingsPage(page);
}

export function openSettingEntry(page: SettingsPage, entry: SettingEntry, from?: string) {
  if ((page === "workspaces" || page === "source-control") && !entry.projectScoped) setSettingsTarget(settingsTarget());
  entry.open?.();
  openSetting(page, entry.id, from);
}

export function openSharing(envId: string) {
  setSettingsTarget(envId);
  openSetting("sharing");
  setSettingsOpen(true);
}

export function openRepositorySettings(envId: string, projectId: string) {
  setProjectSettingsTarget(envId, projectId);
  openSetting("source-control", "settings.repository.scope");
  setSettingsOpen(true);
}

export function openAutomations(envId: string, focus?: Omit<AutomationsFocus, "envId">) {
  batch(() => {
    setSettingsTarget(envId);
    openSetting("automations");
    openAutomationsSettings(focus && (focus.taskId || focus.threadId) ? { ...focus, envId } : undefined);
  });
}

export function backToSettingsNav() {
  targetRow.set(null);
  query.set(origin?.query ?? "");
  returnFocus.set(origin?.id ?? null);
  narrowNav.set(true);
}

export function closeSettings() {
  query.set("");
  origin = null;
  returnFocus.set(null);
  targetRow.set(null);
  narrowNav.set(true);
  setSettingsOpen(false);
}

export function revealAndFocus(view?: ViewRef) {
  view?.reveal({ vertical: "nearest", animated: false });
  view?.focus();
}

export function focusOnRequest(id: () => string, request: () => string | null) {
  const view = signal<ViewRef | undefined>(undefined);
  let handled: ViewRef | undefined;
  effect(() => {
    const target = request() === id() ? view() : undefined;
    if (target && target !== handled) revealAndFocus(target);
    handled = target;
  });
  return (ref: ViewRef) => view.set(ref);
}
