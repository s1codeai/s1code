import { effect, signal, untracked, type ViewRef } from "nsh";
import { latest } from "../../lib/reactive";
import { revealAndFocus } from "../../lib/input";
import { setSettingsTarget } from "../environments/target";
import {
  narrowNav, setSettingsOpen, setSettingsPage, setSettingsSubpage, settingsSubpage, type SettingsPage, type SettingsSubpage,
} from "../../shared/dialogs";
import type { SettingEntry } from "./rows";

export const query = signal("");
export { narrowNav };
export const searchCursor = signal<string | null>(null);
export const targetRow = signal<string | null>(null);
export const returnFocus = signal<string | null>(null);
let origin: { id: string; query: string } | null = null;

const left = signal(false);
export const litRow = () => left() ? null : targetRow();

export function lightRow(id: string) {
  targetRow.set(id);
  left.set(false);
}


export function updateSearch(value: string) {
  returnFocus.set(null);
  targetRow.set(null);
  searchCursor.set(null);
  query.set(value);
}

export function openSetting(page: SettingsPage, row?: string, from?: string, subpage: SettingsSubpage | null = null) {
  origin = from ? { id: from, query: row ? query() : "" } : null;
  searchCursor.set(null);
  returnFocus.set(null);
  narrowNav.set(false);
  left.set(false);
  targetRow.set(row ?? null);
  query.set("");
  setSettingsPage(page, subpage);
}

export function openSettingEntry(page: SettingsPage, entry: SettingEntry, from?: string) {
  if (entry.envId) setSettingsTarget(entry.envId);
  openSetting(page, entry.id, from, entry.subpage);
  entry.run?.();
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

function openFor(envId: string, page: SettingsPage) {
  setSettingsTarget(envId);
  openSetting(page);
  setSettingsOpen(true);
}

export const openMachine = (envId: string) => openFor(envId, "machines");
export const openMachineAgents = (envId: string) => openFor(envId, "agents");

export function openProjectSettings(envId: string, projectId: string) {
  setSettingsTarget(envId);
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
  const subpage = settingsSubpage();
  if (subpage?.kind === "agent" && subpage.action) setSettingsSubpage({ kind: "agent", id: subpage.id });
  query.set("");
  searchCursor.set(null);
  origin = null;
  returnFocus.set(null);
  targetRow.set(null);
  setSettingsOpen(false);
}

export function initialFocusIndex<T>(items: T[], target: string | null, id: (item: T) => string) {
  const index = target ? items.findIndex((item) => id(item) === target) : -1;
  return index < 0 ? undefined : index;
}

const contentHeight = signal(0);
export const settingsHeightChanged = (height: number) => contentHeight.set(height);

export function focusOnRequest(id: () => string, request: () => string | null) {
  const view = signal<ViewRef | undefined>(undefined);
  const measure = latest();
  let handled: ViewRef | undefined;
  effect(() => {
    const target = request() === id() ? view() : undefined;
    if (!target) {
      handled = undefined;
      return;
    }
    if (request === litRow) contentHeight();
    const current = measure();
    void target.measure().then((bounds) => {
      if (!current() || !bounds) return;
      if (target !== handled) revealAndFocus(target);
      else target.reveal({ vertical: "nearest", animated: false });
      handled = target;
    });
    return () => { measure(); };
  });
  return (ref: ViewRef) => view.set(ref);
}

export function litTarget(id: () => string) {
  const focus = focusOnRequest(id, litRow);
  let row: ViewRef | undefined;
  return {
    ref: (view: ViewRef) => {
      row = view;
      focus(view);
    },
    onBlur: () => void row?.measure().then((bounds) => {
      if (bounds && untracked(litRow) === id()) left.set(true);
    }),
  };
}
