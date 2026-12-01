import { signal } from "nsh";

export type WorkbenchTab = "changes" | "subagents";
export type SettingsPage =
  | "general"
  | "agents"
  | "models"
  | "chat"
  | "workspaces"
  | "archived"
  | "shortcuts"
  | "environment"
  | "about";

const drawer = signal(false);
const workbench = signal<WorkbenchTab | null>(null);
const workbenchFile = signal<string | null>(null);
const searchDialog = signal(false);
const settingsDialog = signal(false);
const settingsSection = signal<SettingsPage>("general");
const expanded = signal<Map<string, Set<string>>>(new Map());
const toggled = signal<{ threadId: string; key: string; serial: number } | null>(null);
const drafts = signal<Map<string, string>>(new Map());
const renameTarget = signal<RenameTarget | null>(null);

export type RenamePlace = "title" | "row" | "settings";
export type RenameTarget = { id: string; place: RenamePlace };

export const drawerOpen = () => drawer();
export const setDrawerOpen = (open: boolean) => drawer.set(open);

export const workbenchTab = () => workbench();
export const selectedFile = () => workbenchFile();
export function openWorkbench(tab: WorkbenchTab, file?: string) {
  workbench.set(tab);
  if (file !== undefined) workbenchFile.set(file);
}
export const closeWorkbench = () => workbench.set(null);
export function toggleWorkbench() {
  workbench.set(workbench() ? null : "changes");
}

export const searchOpen = () => searchDialog();
export const setSearchOpen = (open: boolean) => searchDialog.set(open);
export const settingsOpen = () => settingsDialog();
export const setSettingsOpen = (open: boolean) => settingsDialog.set(open);
export const settingsPage = () => settingsSection();
export function openSettings(page?: SettingsPage) {
  if (page) settingsSection.set(page);
  settingsDialog.set(true);
}
export const setSettingsPage = (page: SettingsPage) => settingsSection.set(page);

export function isExpanded(threadId: string | null, key: string): boolean {
  if (!threadId) return false;
  return expanded().get(threadId)?.has(key) ?? false;
}

export function toggleExpanded(threadId: string | null, key: string) {
  if (!threadId) return;
  toggled.update((last) => ({ threadId, key, serial: (last?.serial ?? 0) + 1 }));
  expanded.update((current) => {
    const next = new Map(current);
    const keys = new Set(next.get(threadId) ?? []);
    if (keys.has(key)) keys.delete(key);
    else keys.add(key);
    next.set(threadId, keys);
    return next;
  });
}

export const lastToggled = () => toggled();

export function draftOf(threadId: string | null): string {
  return threadId ? (drafts().get(threadId) ?? "") : "";
}

export function setDraft(threadId: string | null, text: string) {
  if (!threadId) return;
  drafts.update((current) => new Map(current).set(threadId, text));
}

export function isRenaming(id: string, place: RenamePlace): boolean {
  const target = renameTarget();
  return target !== null && target.id === id && target.place === place;
}

export const startRename = (id: string, place: RenamePlace) => renameTarget.set({ id, place });
export const endRename = () => renameTarget.set(null);
