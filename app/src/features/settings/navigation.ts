import { effect, signal, untracked, type ViewRef } from "nsh";
import { revealAndFocus } from "../../lib/input";
import { setSettingsTarget } from "../environments/target";
import {
  setSettingsOpen, setSettingsPage, setSettingsSubpage, settingsSubpage, type SettingsPage, type SettingsSubpage,
} from "../../shared/dialogs";
import type { SettingEntry } from "./rows";

export const query = signal("");
export const narrowNav = signal(true);
export const targetRow = signal<string | null>(null);
export const returnFocus = signal<string | null>(null);
let origin: { id: string; query: string } | null = null;

const left = signal(false);
export const litRow = () => left() ? null : targetRow();

export function lightRow(id: string) {
  targetRow.set(id);
  left.set(false);
}

export function leaveRow(id: string) {
  if (untracked(litRow) === id) left.set(true);
}

export function updateSearch(value: string) {
  returnFocus.set(null);
  targetRow.set(null);
  query.set(value);
}

export function openSetting(page: SettingsPage, row?: string, from?: string, subpage: SettingsSubpage | null = null) {
  if (from) origin = { id: from, query: row ? query() : "" };
  returnFocus.set(null);
  narrowNav.set(false);
  left.set(false);
  targetRow.set(row ?? null);
  query.set("");
  setSettingsPage(page, subpage);
}

export function openSettingEntry(page: SettingsPage, entry: SettingEntry, from?: string) {
  openSetting(page, entry.id, from, entry.subpage);
}

export function openSubpage(next: SettingsSubpage | null) {
  targetRow.set(null);
  setSettingsSubpage(next);
}

const parents: Record<SettingsSubpage["kind"], (subpage: SettingsSubpage) => SettingsSubpage | null> = {
  addAgent: (subpage) => subpage.kind === "addAgent" && subpage.driver ? { kind: "addAgent" } : null,
  agent: () => null,
  agentCommand: (subpage) => subpage.kind === "agentCommand" ? { kind: "agent", id: subpage.id } : null,
  browserProfiles: () => null,
  project: () => null,
  cleanupRules: () => null,
  worktreeList: () => null,
};

export function leaveSubpage(): boolean {
  const current = settingsSubpage();
  if (!current) return false;
  openSubpage(parents[current.kind](current));
  return true;
}

export function openMachine(envId: string) {
  setSettingsTarget(envId);
  openSetting("machines");
  setSettingsOpen(true);
}

export function openProjectSettings(envId: string, projectId: string) {
  openSetting("projects", undefined, undefined, { kind: "project", envId, projectId });
  setSettingsOpen(true);
}

export function openGitSettings() {
  openSetting("git");
  setSettingsOpen(true);
}

export function backToSettingsNav() {
  if (leaveSubpage()) return;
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

export function initialFocusIndex<T>(items: T[], target: string | null, id: (item: T) => string) {
  const index = target ? items.findIndex((item) => id(item) === target) : -1;
  return index < 0 ? undefined : index;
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
