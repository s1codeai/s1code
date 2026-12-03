import { signal, Storage, untracked, windowSize } from "nsh";
import { currentThreadId, LOCAL } from "../../store/client";
import { columnWidth } from "../../ui/layout";

export type WorkbenchPane =
  | { id: "changes"; kind: "changes" }
  | { id: "files"; kind: "files" }
  | { id: `file:${string}`; kind: "file"; path: string; preview: boolean }
  | { id: `term:${string}`; kind: "terminal"; terminalId: string }
  | { id: `chat:${string}`; kind: "chat"; envId: string; threadId: string };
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
export type DetailsRow = "location" | "editor" | "branch" | "changes" | "sessions" | "context";

type ThreadWorkbenchState = {
  panes: WorkbenchPane[];
  activeId: string | null;
  open: boolean;
  maximized: boolean;
};

const widthKey = "workbench-width";
const detailsKey = "details-card";
const detailsRowsKey = "details-rows";
const DEFAULT_WORKBENCH_WIDTH = 540;
const MIN_WORKBENCH_WIDTH = 360;
const MIN_CONVERSATION_WIDTH = 360;
const MAX_CLOSED = 50;
const DEFAULT_HIDDEN_ROWS: DetailsRow[] = ["context"];

const drawer = signal(false);
const panesSignal = signal<WorkbenchPane[]>([]);
const activePaneId = signal<string | null>(null);
const panelOpen = signal(false);
const workbenchFile = signal<string | null>(null);
const fileTargets = signal<Map<string, number>>(new Map());
const workbenchWidth = signal(DEFAULT_WORKBENCH_WIDTH);
const workbenchMaximized = signal(false);
const workbenchByThread = signal<Map<string, ThreadWorkbenchState>>(new Map());
const closedPanes = signal<{ threadId: string; pane: WorkbenchPane }[]>([]);
const details = signal(true);
const hiddenRows = signal<Set<DetailsRow>>(new Set(DEFAULT_HIDDEN_ROWS));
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
export const workbenchOpen = () => panelOpen();
export const activeWorkbenchPane = (): WorkbenchPane | null => {
  if (!panelOpen()) return null;
  const id = activePaneId();
  if (!id) return null;
  return panesSignal().find((pane) => pane.id === id) ?? null;
};
export const activeSideChat = (): { envId: string; threadId: string } | null => {
  const pane = activeWorkbenchPane();
  return pane?.kind === "chat" ? { envId: pane.envId, threadId: pane.threadId } : null;
};
export const selectedFile = () => workbenchFile();
export const fileLineTarget = (path: string) => fileTargets().get(path);
export const workbenchWidthValue = () => workbenchWidth();
export const workbenchMinWidth = MIN_WORKBENCH_WIDTH;
export const workbenchMaxWidth = () =>
  Math.max(MIN_WORKBENCH_WIDTH, Math.min(Math.round(windowSize().width * 0.7), windowSize().width - MIN_CONVERSATION_WIDTH));
export const workbenchIsMaximized = () => panelOpen() && workbenchMaximized();
export const canReopenPane = () => closedPanes().some((entry) => entry.threadId === currentThreadId());

const mainWidthSignal = signal(0);
const peek = signal(false);
const CARD_SPACE = 296;
const MIN_READING = 480;

export const setMainWidth = (width: number) => mainWidthSignal.set(width);
export const detailsFits = () => {
  const width = mainWidthSignal();
  return width - CARD_SPACE >= MIN_READING;
};
export const detailsInset = () => {
  if (!details() || panelOpen() || !detailsFits()) return 0;
  return (mainWidthSignal() - columnWidth) / 2 >= CARD_SPACE ? 0 : CARD_SPACE;
};
export const detailsOpen = () => (detailsFits() ? details() : peek());
export const detailsRowVisible = (row: DetailsRow) => !hiddenRows().has(row);

function snapshot(): ThreadWorkbenchState {
  return { panes: panesSignal(), activeId: activePaneId(), open: panelOpen(), maximized: workbenchMaximized() };
}

function persist(threadId: string | null = currentThreadId()) {
  if (!threadId) return;
  const state = snapshot();
  workbenchByThread.update((current) => new Map(current).set(threadId, state));
}

function insertPane(panes: WorkbenchPane[], pane: WorkbenchPane, after: string | null): WorkbenchPane[] {
  const existing = panes.findIndex((candidate) => candidate.id === pane.id);
  if (existing !== -1) {
    const current = panes[existing]!;
    if (current.kind === "file" && pane.kind === "file" && current.preview && !pane.preview) {
      return panes.map((candidate, index) => (index === existing ? pane : candidate));
    }
    return panes;
  }
  if (pane.kind === "file" && pane.preview) {
    const preview = panes.findIndex((candidate) => candidate.kind === "file" && candidate.preview);
    if (preview !== -1) return panes.map((candidate, index) => (index === preview ? pane : candidate));
  }
  const anchor = after ? panes.findIndex((candidate) => candidate.id === after) : -1;
  if (anchor === -1) return [...panes, pane];
  return [...panes.slice(0, anchor + 1), pane, ...panes.slice(anchor + 1)];
}

export function openWorkbenchPane(pane: WorkbenchPane, targetThreadId?: string | null) {
  const current = currentThreadId();
  const owner = targetThreadId ?? current;
  if (!owner) return;
  if (owner !== current) {
    const saved = workbenchByThread().get(owner);
    const panes = insertPane(saved?.panes ?? [], pane, saved?.activeId ?? null);
    workbenchByThread.update((map) =>
      new Map(map).set(owner, { panes, activeId: pane.id, open: true, maximized: saved?.maximized ?? false }),
    );
    return;
  }
  panesSignal.set(insertPane(panesSignal(), pane, activePaneId()));
  activePaneId.set(pane.id);
  panelOpen.set(true);
  persist(owner);
}

export function openWorkbench(kind: "changes" | "files", file?: string) {
  if (file !== undefined) workbenchFile.set(file);
  openWorkbenchPane(kind === "changes" ? { id: "changes", kind: "changes" } : { id: "files", kind: "files" });
}

export function openFileInWorkbench(path: string, line?: number, pinned = false) {
  fileTargets.update((current) => {
    const next = new Map(current);
    if (line === undefined) next.delete(path);
    else next.set(path, line);
    return next;
  });
  openWorkbenchPane({ id: `file:${path}`, kind: "file", path, preview: !pinned });
}

export function pinPane(id: string) {
  const panes = panesSignal();
  if (!panes.some((pane) => pane.id === id && pane.kind === "file" && pane.preview)) return;
  panesSignal.set(panes.map((pane) => (pane.id === id && pane.kind === "file" ? { ...pane, preview: false } : pane)));
  persist();
}

export function openTerminalPane(terminalId: string) {
  openWorkbenchPane({ id: `term:${terminalId}`, kind: "terminal", terminalId });
}

export function replaceTerminalPane(oldId: string, newId: string) {
  const from = `term:${oldId}`;
  const to: WorkbenchPane = { id: `term:${newId}`, kind: "terminal", terminalId: newId };
  panesSignal.set(panesSignal().map((pane) => (pane.id === from ? to : pane)));
  if (activePaneId() === from) activePaneId.set(to.id);
  persist();
}

export function openSideChat(threadId: string, envId: string = LOCAL, parentThreadId?: string | null) {
  openWorkbenchPane({ id: `chat:${threadId}`, kind: "chat", envId, threadId }, parentThreadId);
}

export function selectWorkbenchPane(id: string) {
  if (!panesSignal().some((pane) => pane.id === id)) return;
  activePaneId.set(id);
  panelOpen.set(true);
  persist();
}

function remember(panes: WorkbenchPane[]) {
  const threadId = currentThreadId();
  if (!threadId) return;
  const kept = panes.filter((pane) => pane.kind !== "terminal");
  if (kept.length === 0) return;
  closedPanes.update((current) => [...current, ...kept.map((pane) => ({ threadId, pane }))].slice(-MAX_CLOSED));
}

function removePanes(ids: Set<string>) {
  const panes = panesSignal();
  const removed = panes.filter((pane) => ids.has(pane.id));
  if (removed.length === 0) return;
  remember(removed);
  const next = panes.filter((pane) => !ids.has(pane.id));
  const active = activePaneId();
  if (next.length === 0) {
    panesSignal.set([]);
    activePaneId.set(null);
    panelOpen.set(false);
    workbenchMaximized.set(false);
    persist();
    return;
  }
  let nextActive = active;
  if (active === null || ids.has(active)) {
    const index = panes.findIndex((pane) => pane.id === active);
    const before = panes.slice(0, Math.max(index, 0)).reverse().find((pane) => !ids.has(pane.id));
    nextActive = (before ?? next[0]!).id;
  }
  panesSignal.set(next);
  activePaneId.set(nextActive);
  persist();
}

export function closeWorkbenchPane(id?: string) {
  const target = id ?? activePaneId();
  if (target) removePanes(new Set([target]));
}

export function closeOtherPanes(id: string) {
  removePanes(new Set(panesSignal().filter((pane) => pane.id !== id).map((pane) => pane.id)));
}

export function closePanesRightOf(id: string) {
  const panes = panesSignal();
  const index = panes.findIndex((pane) => pane.id === id);
  if (index === -1) return;
  removePanes(new Set(panes.slice(index + 1).map((pane) => pane.id)));
}

export function closeAllPanes() {
  removePanes(new Set(panesSignal().map((pane) => pane.id)));
}

export function reopenClosedPane() {
  const threadId = currentThreadId();
  const stack = closedPanes();
  let index = stack.length - 1;
  while (index >= 0 && stack[index]!.threadId !== threadId) index -= 1;
  if (index < 0) return;
  const entry = stack[index]!;
  closedPanes.set([...stack.slice(0, index), ...stack.slice(index + 1)]);
  openWorkbenchPane(entry.pane);
}

export function forgetPane(id: string) {
  closedPanes.update((current) => current.filter((entry) => entry.pane.id !== id));
}

export function hideWorkbench() {
  panelOpen.set(false);
  workbenchMaximized.set(false);
  persist();
}

export function showWorkbench() {
  if (panelOpen()) return;
  const panes = panesSignal();
  if (panes.length > 0 && !panes.some((pane) => pane.id === activePaneId())) activePaneId.set(panes[0]!.id);
  panelOpen.set(true);
  persist();
}

export function toggleWorkbench() {
  if (panelOpen()) hideWorkbench();
  else showWorkbench();
}

export function toggleWorkbenchPane(kind: "changes" | "files") {
  if (activeWorkbenchPane()?.id === kind) hideWorkbench();
  else openWorkbench(kind);
}

export function toggleActiveKind(kind: WorkbenchPane["kind"], open: () => void) {
  if (activeWorkbenchPane()?.kind === kind) {
    hideWorkbench();
    return;
  }
  const existing = panesSignal().find((pane) => pane.kind === kind);
  if (existing) selectWorkbenchPane(existing.id);
  else open();
}

export function setWorkbenchWidth(width: number) {
  const clamped = Math.round(Math.max(MIN_WORKBENCH_WIDTH, Math.min(workbenchMaxWidth(), width)));
  workbenchWidth.set(clamped);
  Storage.setItem(widthKey, String(clamped)).catch(() => {});
}

export function resetWorkbenchWidth() {
  setWorkbenchWidth(DEFAULT_WORKBENCH_WIDTH);
}

export function toggleWorkbenchMaximized() {
  if (!panelOpen()) showWorkbench();
  workbenchMaximized.update((current) => !current);
  persist();
}

export function toggleDetails() {
  if (!detailsFits()) {
    peek.set(!peek());
    return;
  }
  peek.set(false);
  const next = !details();
  details.set(next);
  Storage.setItem(detailsKey, next ? "1" : "0").catch(() => {});
}

export function setDetailsRowVisible(row: DetailsRow, visible: boolean) {
  const next = new Set(hiddenRows());
  if (visible) next.delete(row);
  else next.add(row);
  hiddenRows.set(next);
  Storage.setItem(detailsRowsKey, JSON.stringify([...next])).catch(() => {});
}

export function resetDetailsRows() {
  hiddenRows.set(new Set(DEFAULT_HIDDEN_ROWS));
  Storage.removeItem(detailsRowsKey).catch(() => {});
}

export function restoreWorkbenchForThread(threadId: string | null) {
  untracked(() => {
    const saved = threadId ? workbenchByThread().get(threadId) : undefined;
    panesSignal.set(saved?.panes ?? []);
    activePaneId.set(saved?.activeId ?? null);
    panelOpen.set(saved?.open ?? false);
    workbenchMaximized.set(saved?.maximized ?? false);
  });
}

export function forgetThreadWorkbench(threadId: string) {
  workbenchByThread.update((current) => {
    if (!current.has(threadId)) return current;
    const next = new Map(current);
    next.delete(threadId);
    return next;
  });
  closedPanes.update((current) => current.filter((entry) => entry.threadId !== threadId));
}

export async function restoreWorkbench() {
  const [savedWidth, savedDetails, savedRows] = await Promise.all([
    Storage.getItem(widthKey).catch(() => null),
    Storage.getItem(detailsKey).catch(() => null),
    Storage.getItem(detailsRowsKey).catch(() => null),
  ]);
  const width = savedWidth === null ? Number.NaN : Number(savedWidth);
  if (Number.isFinite(width)) workbenchWidth.set(Math.max(MIN_WORKBENCH_WIDTH, Math.round(width)));
  if (savedDetails !== null) details.set(savedDetails === "1");
  if (savedRows !== null) {
    try {
      const rows = JSON.parse(savedRows);
      if (Array.isArray(rows)) hiddenRows.set(new Set(rows.filter((row): row is DetailsRow => typeof row === "string")));
    } catch {
      hiddenRows.set(new Set(DEFAULT_HIDDEN_ROWS));
    }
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
