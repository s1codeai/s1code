import { signal } from "nsh";

export type WorkbenchTab = "changes" | "subagents";

const drawer = signal(false);
const workbench = signal<WorkbenchTab | null>(null);
const workbenchFile = signal<string | null>(null);
const approvalsDialog = signal(false);
const settingsDialog = signal(false);
const expanded = signal<Map<string, Set<string>>>(new Map());
const drafts = signal<Map<string, string>>(new Map());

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

export const approvalsOpen = () => approvalsDialog();
export const setApprovalsOpen = (open: boolean) => approvalsDialog.set(open);
export const settingsOpen = () => settingsDialog();
export const setSettingsOpen = (open: boolean) => settingsDialog.set(open);

export function isExpanded(threadId: string | null, key: string): boolean {
  if (!threadId) return false;
  return expanded().get(threadId)?.has(key) ?? false;
}

export function toggleExpanded(threadId: string | null, key: string) {
  if (!threadId) return;
  expanded.update((current) => {
    const next = new Map(current);
    const keys = new Set(next.get(threadId) ?? []);
    if (keys.has(key)) keys.delete(key);
    else keys.add(key);
    next.set(threadId, keys);
    return next;
  });
}

export function draftOf(threadId: string | null): string {
  return threadId ? (drafts().get(threadId) ?? "") : "";
}

export function setDraft(threadId: string | null, text: string) {
  if (!threadId) return;
  drafts.update((current) => new Map(current).set(threadId, text));
}
