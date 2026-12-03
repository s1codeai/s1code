import { signal, Storage, untracked } from "nsh";
import { currentThreadId, LOCAL } from "../../store/client";
import { isNarrow } from "../../ui/layout";

export type WorkbenchPane =
  | { id: "changes"; kind: "changes" }
  | { id: "files"; kind: "files" }
  | { id: `chat:${string}`; kind: "chat"; envId: string; threadId: string };
export type WorkbenchLayout = "conversation" | "split" | "workbench";
export type FileTarget = { path: string; line?: number };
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

type ThreadWorkbenchState = {
  panes: WorkbenchPane[];
  activeId: string | null;
  lastActiveId: string | null;
};

const widthKey = "workbench-width";
const DEFAULT_WORKBENCH_WIDTH = 420;
const MIN_WORKBENCH_WIDTH = 300;
const MAX_WORKBENCH_WIDTH = 840;

const drawer = signal(false);
const panesSignal = signal<WorkbenchPane[]>([]);
const activePaneId = signal<string | null>(null);
const workbenchFile = signal<string | null>(null);
const fileTarget = signal<FileTarget | null>(null);
const workbenchWidth = signal(DEFAULT_WORKBENCH_WIDTH);
const workbenchMaximized = signal(false);
const workbenchByThread = signal<Map<string, ThreadWorkbenchState>>(new Map());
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

export const workbenchPanes = () => panesSignal();
export const workbenchActiveId = () => activePaneId();
export const workbenchOpen = () => activePaneId() !== null && panesSignal().length > 0;
export const activeWorkbenchPane = (): WorkbenchPane | null => {
  const id = activePaneId();
  if (!id) return null;
  return panesSignal().find((pane) => pane.id === id) ?? null;
};
export const activeSideChat = (): { envId: string; threadId: string } | null => {
  const pane = activeWorkbenchPane();
  return pane?.kind === "chat" ? { envId: pane.envId, threadId: pane.threadId } : null;
};
export const selectedFile = () => workbenchFile();
export const selectedFileTarget = () => fileTarget();
export const workbenchWidthValue = () => workbenchWidth();
export const workbenchMinWidth = MIN_WORKBENCH_WIDTH;
export const workbenchMaxWidth = MAX_WORKBENCH_WIDTH;
export const workbenchIsMaximized = () => workbenchMaximized();

export const workbenchLayout = (): WorkbenchLayout => {
  if (!workbenchOpen()) return "conversation";
  return workbenchMaximized() ? "workbench" : "split";
};

function saveThreadState(threadId: string | null, state: ThreadWorkbenchState) {
  if (!threadId) return;
  workbenchByThread.update((current) => new Map(current).set(threadId, state));
}

function addOrActivate(panes: WorkbenchPane[], pane: WorkbenchPane): WorkbenchPane[] {
  if (panes.some((existing) => existing.id === pane.id)) return panes;
  return [...panes, pane];
}

export function openWorkbenchPane(pane: WorkbenchPane, file?: string, targetThreadId?: string | null) {
  const current = currentThreadId();
  const owner = targetThreadId ?? current;
  if (file !== undefined) workbenchFile.set(file);
  if (owner && owner !== current) {
    const existing = workbenchByThread().get(owner);
    const nextPanes = addOrActivate(existing?.panes ?? [], pane);
    saveThreadState(owner, { panes: nextPanes, activeId: pane.id, lastActiveId: pane.id });
    return;
  }
  const nextPanes = addOrActivate(panesSignal(), pane);
  panesSignal.set(nextPanes);
  activePaneId.set(pane.id);
  saveThreadState(owner, { panes: nextPanes, activeId: pane.id, lastActiveId: pane.id });
}

export function openWorkbench(kind: "changes" | "files", file?: string) {
  openWorkbenchPane({ id: kind, kind }, file);
}

export function openFileInWorkbench(path: string, line?: number) {
  fileTarget.set({ path, line });
  openWorkbench("files");
}

export function clearFileTarget() {
  fileTarget.set(null);
}

export function openSideChat(threadId: string, envId: string = LOCAL, parentThreadId?: string | null) {
  openWorkbenchPane({ id: `chat:${threadId}`, kind: "chat", envId, threadId }, undefined, parentThreadId);
}

export function selectWorkbenchPane(id: string) {
  const panes = panesSignal();
  if (!panes.some((pane) => pane.id === id)) return;
  activePaneId.set(id);
  saveThreadState(currentThreadId(), { panes, activeId: id, lastActiveId: id });
}

export function closeWorkbenchPane(id?: string) {
  const targetId = id ?? activePaneId();
  if (!targetId) return;
  const panes = panesSignal();
  const index = panes.findIndex((pane) => pane.id === targetId);
  if (index === -1) return;
  const nextPanes = panes.filter((pane) => pane.id !== targetId);
  if (nextPanes.length === 0) {
    panesSignal.set([]);
    activePaneId.set(null);
    workbenchMaximized.set(false);
    saveThreadState(currentThreadId(), { panes: [], activeId: null, lastActiveId: null });
    return;
  }
  const currentActive = activePaneId();
  const nextActive =
    targetId === currentActive
      ? nextPanes[Math.min(index, nextPanes.length - 1)]!.id
      : currentActive;
  panesSignal.set(nextPanes);
  activePaneId.set(nextActive);
  saveThreadState(currentThreadId(), { panes: nextPanes, activeId: nextActive, lastActiveId: nextActive });
}

export function toggleWorkbenchPane(kind: "changes" | "files") {
  if (activeWorkbenchPane()?.id === kind) closeWorkbenchPane(kind);
  else openWorkbench(kind);
}

export function hideWorkbench() {
  const panes = panesSignal();
  const last = activePaneId() ?? workbenchByThread().get(currentThreadId() ?? "")?.lastActiveId ?? null;
  activePaneId.set(null);
  workbenchMaximized.set(false);
  saveThreadState(currentThreadId(), { panes, activeId: null, lastActiveId: last });
}

function showWorkbench() {
  if (workbenchOpen()) return;
  const panes = panesSignal();
  if (panes.length > 0) {
    const saved = currentThreadId() ? workbenchByThread().get(currentThreadId()!)?.lastActiveId : null;
    const next = (saved && panes.some((pane) => pane.id === saved) ? saved : panes[0]!.id);
    activePaneId.set(next);
    saveThreadState(currentThreadId(), { panes, activeId: next, lastActiveId: next });
    return;
  }
  openWorkbench("changes");
}

export function setWorkbenchWidth(width: number) {
  const clamped = Math.round(Math.max(MIN_WORKBENCH_WIDTH, Math.min(MAX_WORKBENCH_WIDTH, width)));
  workbenchWidth.set(clamped);
  Storage.setItem(widthKey, String(clamped)).catch(() => {});
}

export function toggleWorkbenchMaximized() {
  workbenchMaximized.update((current) => !current);
}

export function setWorkbenchLayout(layout: WorkbenchLayout) {
  if (layout === "conversation") {
    hideWorkbench();
    return;
  }
  showWorkbench();
  workbenchMaximized.set(layout === "workbench");
}

export function cycleWorkbenchLayout() {
  if (isNarrow()) {
    setWorkbenchLayout(workbenchOpen() ? "conversation" : "workbench");
    return;
  }
  switch (workbenchLayout()) {
    case "conversation":
      setWorkbenchLayout("split");
      return;
    case "split":
      setWorkbenchLayout("workbench");
      return;
    default:
      setWorkbenchLayout("conversation");
  }
}

export function restoreWorkbenchForThread(threadId: string | null) {
  untracked(() => {
    fileTarget.set(null);
    const saved = threadId ? workbenchByThread().get(threadId) : undefined;
    if (saved && saved.panes.length > 0) {
      panesSignal.set(saved.panes);
      activePaneId.set(saved.activeId);
      if (!saved.activeId) workbenchMaximized.set(false);
    } else {
      panesSignal.set([]);
      activePaneId.set(null);
      workbenchMaximized.set(false);
    }
  });
}

export async function restoreWorkbench() {
  const saved = await Storage.getItem(widthKey).catch(() => null);
  const width = saved === null ? Number.NaN : Number(saved);
  if (Number.isFinite(width)) {
    workbenchWidth.set(Math.max(MIN_WORKBENCH_WIDTH, Math.min(MAX_WORKBENCH_WIDTH, Math.round(width))));
  }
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
