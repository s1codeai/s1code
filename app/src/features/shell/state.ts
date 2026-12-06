import { signal, Storage, untracked, windowSize } from "nsh";
import { composerDrafts, currentThreadId, LOCAL } from "../../store/client";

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
  | "usage"
  | "shortcuts"
  | "environment"
  | "about";
export type DetailsRow = "location" | "editor" | "branch" | "changes" | "git" | "subagents" | "context";

export type FileStop = string | null;

type ThreadWorkbenchState = {
  panes: WorkbenchPane[];
  activeId: string | null;
  chatFocus: string[];
  open: boolean;
  maximized: boolean;
  back: FileStop[];
  forward: FileStop[];
  recent: string[];
};

const widthKey = "workbench-width";
const detailsKey = "details-card";
const detailsRowsKey = "details-card-rows";
const contextOpenKey = "details-context-open";
const crewOpenKey = "details-crew-open";
const fileTreeKey = "files-tree-open";
const MAX_FILE_HISTORY = 50;
const MAX_RECENT_FILES = 8;
const DEFAULT_WORKBENCH_WIDTH = 540;
const MIN_WORKBENCH_WIDTH = 360;
const MIN_CONVERSATION_WIDTH = 360;
const MAX_CLOSED = 50;
const DEFAULT_HIDDEN_ROWS: DetailsRow[] = [];

const drawer = signal(false);
const panesSignal = signal<WorkbenchPane[]>([]);
const activePaneId = signal<string | null>(null);
const chatFocus = signal<string[]>([]);
const panelOpen = signal(false);
const workbenchFile = signal<string | null>(null);
const fileTargets = signal<Map<string, number>>(new Map());
const workbenchWidth = signal(DEFAULT_WORKBENCH_WIDTH);
const workbenchMaximized = signal(false);
const fileBack = signal<FileStop[]>([]);
const fileForward = signal<FileStop[]>([]);
const fileRecent = signal<string[]>([]);
const fileTree = signal(true);
const workbenchByThread = signal<Map<string, ThreadWorkbenchState>>(new Map());
const closedPanes = signal<{ threadId: string; pane: WorkbenchPane }[]>([]);
const details = signal(false);
const hiddenRows = signal<Set<DetailsRow>>(new Set(DEFAULT_HIDDEN_ROWS));
const contextOpen = signal(false);
const crewOpen = signal(false);
const searchDialog = signal(false);
const settingsDialog = signal(false);
const settingsSection = signal<SettingsPage>("general");
const expanded = signal<Map<string, Set<string>>>(new Map());
const toggled = signal<{ threadId: string; key: string; serial: number } | null>(null);
const draftRevision = signal(0);
const draftFocus = signal<string | null>(null);
const draftsKey = "composer-drafts";
let savingDrafts = Promise.resolve();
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
export function recentlyFocusedChats(): Extract<WorkbenchPane, { kind: "chat" }>[] {
  return chatFocus().flatMap((id) => {
    const pane = panesSignal().find((entry) => entry.id === id);
    return pane?.kind === "chat" ? [pane] : [];
  });
}

export const selectedFile = () => workbenchFile();
export const fileLineTarget = (path: string) => fileTargets().get(path);
export const workbenchWidthValue = () => workbenchWidth();
export const workbenchMinWidth = MIN_WORKBENCH_WIDTH;
export const workbenchMaxWidth = () =>
  Math.max(MIN_WORKBENCH_WIDTH, Math.min(Math.round(windowSize().width * 0.7), windowSize().width - MIN_CONVERSATION_WIDTH));
export const canFileBack = () => fileBack().length > 0;
export const canFileForward = () => fileForward().length > 0;
export const fileTreeOpen = () => fileTree();
export const recentFiles = () => fileRecent();
export function setFileTreeOpen(open: boolean) {
  fileTree.set(open);
  Storage.setItem(fileTreeKey, open ? "1" : "0").catch(() => {});
}
export const workbenchIsMaximized = () => panelOpen() && workbenchMaximized();
export const canReopenPane = () => closedPanes().some((entry) => entry.threadId === currentThreadId());

export const detailsOpen = () => details();
export const detailsRowVisible = (row: DetailsRow) => !hiddenRows().has(row);
export const contextExpanded = () => contextOpen();
export const crewExpanded = () => crewOpen();

export function toggleCrewExpanded() {
  const next = !crewOpen();
  crewOpen.set(next);
  Storage.setItem(crewOpenKey, next ? "1" : "0").catch(() => {});
}

export function toggleContextExpanded() {
  const next = !contextOpen();
  contextOpen.set(next);
  Storage.setItem(contextOpenKey, next ? "1" : "0").catch(() => {});
}

function snapshot(): ThreadWorkbenchState {
  return { panes: panesSignal(), activeId: activePaneId(), chatFocus: chatFocus(), open: panelOpen(), maximized: workbenchMaximized(), back: fileBack(), forward: fileForward(), recent: fileRecent() };
}

function persist(threadId: string | null = currentThreadId()) {
  if (!threadId) return;
  const state = snapshot();
  workbenchByThread.update((current) => new Map(current).set(threadId, state));
}

function insertPane(panes: WorkbenchPane[], pane: WorkbenchPane, after: string | null): WorkbenchPane[] {
  if (panes.some((candidate) => candidate.id === pane.id)) return panes;
  const anchor = after ? panes.findIndex((candidate) => candidate.id === after) : -1;
  if (anchor === -1) return [...panes, pane];
  return [...panes.slice(0, anchor + 1), pane, ...panes.slice(anchor + 1)];
}

function recordChatFocus(historical: string[], id: string): string[] {
  return [id, ...historical.filter((entry) => entry !== id)];
}

function focusPane(id: string | null) {
  if (id && panesSignal().some((pane) => pane.id === id && pane.kind === "chat")) {
    chatFocus.update((historical) => recordChatFocus(historical, id));
  }
  activePaneId.set(id);
}

export function openWorkbenchPane(pane: WorkbenchPane, targetThreadId?: string | null) {
  const current = currentThreadId();
  const owner = targetThreadId ?? current;
  if (!owner) return;
  if (owner !== current) {
    const saved = workbenchByThread().get(owner);
    const panes = insertPane(saved?.panes ?? [], pane, saved?.activeId ?? null);
    workbenchByThread.update((map) =>
      new Map(map).set(owner, {
        panes,
        activeId: pane.id,
        chatFocus: pane.kind === "chat" ? recordChatFocus(saved?.chatFocus ?? [], pane.id) : saved?.chatFocus ?? [],
        open: true,
        maximized: saved?.maximized ?? false,
        back: saved?.back ?? [],
        forward: saved?.forward ?? [],
        recent: saved?.recent ?? [],
      }),
    );
    return;
  }
  panesSignal.set(insertPane(panesSignal(), pane, activePaneId()));
  focusPane(pane.id);
  panelOpen.set(true);
  persist(owner);
}

export function openWorkbench(kind: "changes" | "files", file?: string) {
  if (file !== undefined) workbenchFile.set(file);
  openWorkbenchPane(kind === "changes" ? { id: "changes", kind: "changes" } : { id: "files", kind: "files" });
}

function stopOf(pane: WorkbenchPane | null): FileStop | undefined {
  if (pane?.kind === "file") return pane.path;
  if (pane?.kind === "files") return null;
  return undefined;
}

export const activeFileStop = (): FileStop | undefined => stopOf(activeWorkbenchPane());

function reusableSlot(panes: WorkbenchPane[], activeId: string | null): string | undefined {
  const active = panes.find((pane) => pane.id === activeId);
  if (active && (active.kind === "files" || (active.kind === "file" && active.preview))) return active.id;
  return panes.find((pane) => pane.kind === "file" && pane.preview)?.id;
}

export function placeFile(panes: WorkbenchPane[], activeId: string | null, path: string, pinned: boolean): WorkbenchPane[] {
  const pane: WorkbenchPane = { id: `file:${path}`, kind: "file", path, preview: !pinned };
  const existing = panes.find((candidate) => candidate.id === pane.id);
  if (existing) return pinned ? panes.map((candidate) => (candidate.id === pane.id ? pane : candidate)) : panes;
  const slot = reusableSlot(panes, activeId);
  if (slot) return panes.map((candidate) => (candidate.id === slot ? pane : candidate));
  return insertPane(panes, pane, activeId);
}

function recordStop(to: FileStop) {
  const from = activeFileStop();
  if (from === undefined || from === to) return;
  fileBack.set([...fileBack(), from].slice(-MAX_FILE_HISTORY));
  fileForward.set([]);
}

function showFile(path: string, pinned: boolean) {
  fileRecent.set([path, ...fileRecent().filter((entry) => entry !== path)].slice(0, MAX_RECENT_FILES));
  panesSignal.set(placeFile(panesSignal(), activePaneId(), path, pinned));
  activePaneId.set(`file:${path}`);
  panelOpen.set(true);
  persist();
}

function showFilesHome() {
  const panes = panesSignal();
  const home: WorkbenchPane = { id: "files", kind: "files" };
  if (!panes.some((pane) => pane.id === home.id)) {
    const active = panes.find((pane) => pane.id === activePaneId());
    panesSignal.set(
      active?.kind === "file" && active.preview
        ? panes.map((pane) => (pane.id === active.id ? home : pane))
        : insertPane(panes, home, activePaneId()),
    );
  }
  activePaneId.set(home.id);
  panelOpen.set(true);
  persist();
}

function showStop(stop: FileStop) {
  if (stop === null) showFilesHome();
  else showFile(stop, false);
}

export function openFileInWorkbench(path: string, line?: number, pinned = false) {
  if (!currentThreadId()) return;
  fileTargets.update((current) => {
    const next = new Map(current);
    if (line === undefined) next.delete(path);
    else next.set(path, line);
    return next;
  });
  recordStop(path);
  showFile(path, pinned);
}

export function fileGoBack() {
  const back = fileBack();
  const target = back[back.length - 1];
  if (target === undefined) return;
  const from = activeFileStop();
  fileBack.set(back.slice(0, -1));
  if (from !== undefined) fileForward.set([...fileForward(), from]);
  showStop(target);
}

export function fileGoForward() {
  const forward = fileForward();
  const target = forward[forward.length - 1];
  if (target === undefined) return;
  const from = activeFileStop();
  fileForward.set(forward.slice(0, -1));
  if (from !== undefined) fileBack.set([...fileBack(), from].slice(-MAX_FILE_HISTORY));
  showStop(target);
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
  focusPane(id);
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
  chatFocus.update((historical) => historical.filter((id) => !ids.has(id)));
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
  focusPane(nextActive);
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
  if (panes.length > 0 && !panes.some((pane) => pane.id === activePaneId())) focusPane(panes[0]!.id);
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
  const next = !details();
  details.set(next);
  Storage.setItem(detailsKey, next ? "1" : "0").catch(() => {});
}

export function revealContext() {
  if (!details()) {
    details.set(true);
    Storage.setItem(detailsKey, "1").catch(() => {});
  }
  if (!contextOpen()) {
    contextOpen.set(true);
    Storage.setItem(contextOpenKey, "1").catch(() => {});
  }
  if (hiddenRows().has("context")) setDetailsRowVisible("context", true);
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
    chatFocus.set(saved?.chatFocus ?? []);
    panelOpen.set(saved?.open ?? false);
    workbenchMaximized.set(saved?.maximized ?? false);
    fileBack.set(saved?.back ?? []);
    fileForward.set(saved?.forward ?? []);
    fileRecent.set(saved?.recent ?? []);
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
  const [savedWidth, savedDetails, savedRows, savedContext, savedTree, savedCrew] = await Promise.all([
    Storage.getItem(widthKey).catch(() => null),
    Storage.getItem(detailsKey).catch(() => null),
    Storage.getItem(detailsRowsKey).catch(() => null),
    Storage.getItem(contextOpenKey).catch(() => null),
    Storage.getItem(fileTreeKey).catch(() => null),
    Storage.getItem(crewOpenKey).catch(() => null),
  ]);
  contextOpen.set(savedContext === "1");
  crewOpen.set(savedCrew === "1");
  if (savedTree !== null) fileTree.set(savedTree === "1");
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
const usageFocus = signal<"limits" | "tokens" | null>(null);
export const usageSettingsFocus = () => usageFocus();
export function openUsageSettings(section: "limits" | "tokens") {
  openSettings("usage");
  usageFocus.set(section);
}

const worktreeFocus = signal<string | true | null>(null);
export const showWorktreeSettingsFirst = () => worktreeFocus() !== null;
export const focusedWorktree = () => {
  const focused = worktreeFocus();
  return typeof focused === "string" ? focused : null;
};
export const setSettingsOpen = (open: boolean) => {
  if (!open) {
    worktreeFocus.set(null);
    usageFocus.set(null);
  }
  settingsDialog.set(open);
};
export function focusWorktreeSettings(path?: string) {
  openSettings("workspaces");
  worktreeFocus.set(path ?? true);
}
export const settingsPage = () => settingsSection();
export function openSettings(page?: SettingsPage) {
  usageFocus.set(null);
  if (page) settingsSection.set(page);
  settingsDialog.set(true);
}
export function setSettingsPage(page: SettingsPage) {
  usageFocus.set(null);
  settingsSection.set(page);
}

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

export async function restoreDrafts() {
  const saved = await Storage.getItem(draftsKey).catch(() => null);
  composerDrafts.restore(saved ?? "{}");
  draftRevision.update((value) => value + 1);
}

export function draftsChanged() {
  draftRevision.update((value) => value + 1);
  const snapshot = composerDrafts.snapshot();
  savingDrafts = savingDrafts.then(() => Storage.setItem(draftsKey, snapshot)).catch(() => {});
}

export function draftOf(threadId: string | null): string {
  draftRevision();
  return threadId ? composerDrafts.text(threadId) : "";
}

export function draftReferenceOffsets(threadId: string | null | undefined, text: string): ReadonlySet<number> {
  return new Set(threadId ? composerDrafts.referenceOffsets(threadId, text) : []);
}

export function setDraft(threadId: string | null, text: string) {
  if (!threadId) return;
  composerDrafts.setText(threadId, text);
  draftsChanged();
}

export function appendDraftContext(threadId: string, record: object) {
  const link = composerDrafts.addContext(threadId, record);
  if (link == null) return false;
  draftsChanged();
  return true;
}

export const draftFocusRequested = (threadId: string) => draftFocus() === threadId;
export const requestDraftFocus = (threadId: string) => draftFocus.set(threadId);

export function takeDraftFocus(threadId: string | null | undefined): boolean {
  if (!threadId || draftFocus() !== threadId) return false;
  draftFocus.set(null);
  return true;
}

export function isRenaming(id: string, place: RenamePlace): boolean {
  const target = renameTarget();
  return target !== null && target.id === id && target.place === place;
}

export const startRename = (id: string, place: RenamePlace) => renameTarget.set({ id, place });
export const endRename = () => renameTarget.set(null);
