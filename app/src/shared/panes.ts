import { signal } from "nsh";
import { dismissTools } from "./layout";
import { json, persisted } from "../lib/persisted";
import { currentEnvId, currentThreadId } from "../store/selection";
import { LOCAL, threadKey } from "../store/session";
import type { PullRequestView, ThreadIssueView, ThreadRef, ThreadView } from "../store/types";

export type WorkbenchPane =
  | { id: "changes"; kind: "changes" }
  | { id: "files"; kind: "files" }
  | { id: "history"; kind: "history" }
  | { id: "linked"; kind: "linked" }
  | { id: "crew"; kind: "crew" }
  | { id: `pr:${string}`; kind: "pr"; url: string; number: number; stackAnchor?: string; issueAnchor?: string }
  | { id: `issue:${string}`; kind: "issue"; url: string; displayKey: string }
  | { id: `file:${string}`; kind: "file"; path: string; preview: boolean }
  | { id: `render:${string}`; kind: "render"; envId: string; threadId: string; attachmentId: string; title: string }
  | { id: `web:${string}`; kind: "browser"; envId: string; threadId: string; tabId: string }
  | { id: `term:${string}`; kind: "terminal"; terminalId: string }
  | { id: `chat:${string}`; kind: "chat"; envId: string; threadId: string };

type FileStop = string | null;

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

const MAX_FILE_HISTORY = 50;
const MAX_RECENT_FILES = 8;
const MAX_CLOSED = 50;
const MAX_SAVED_THREADS = 50;
let displayedOwner: string | null = null;
const panesSignal = signal<WorkbenchPane[]>([]);
const activePaneId = signal<string | null>(null);
const chatFocus = signal<string[]>([]);
const panelOpen = signal(false);
const workbenchFile = signal<string | null>(null);
const fileTargets = signal<Map<string, number>>(new Map());
const workbenchMaximized = signal(false);
const fileBack = signal<FileStop[]>([]);
const fileForward = signal<FileStop[]>([]);
const fileRecent = signal<string[]>([]);
const workbenchByThread = persisted("workbench-by-thread", new Map<string, ThreadWorkbenchState>(), {
  parse: json(readSavedWorkbenches).parse,
  format: (map) => JSON.stringify([...map].slice(-MAX_SAVED_THREADS).map(([threadId, state]) => [threadId, storable(state)])),
});
const closedPanes = signal<{ threadId: string; pane: WorkbenchPane }[]>([]);

export const workbenchPanes = () => panesSignal();
export const workbenchActiveId = () => activePaneId();
export const workbenchOpen = () => panelOpen();
export function workbenchOwner() {
  const envId = currentEnvId();
  const threadId = currentThreadId();
  return envId && threadId ? threadKey({ envId, threadId }) : null;
}

export const workbenchChoice = (thread: ThreadRef) => workbenchByThread().get(threadKey(thread));

export const activeWorkbenchPane = (): WorkbenchPane | null => {
  if (!panelOpen()) return null;
  const id = activePaneId();
  if (!id) return null;
  return panesSignal().find((pane) => pane.id === id) ?? null;
};

export const activeSideChat = (): ThreadRef | null => {
  const pane = activeWorkbenchPane();
  return pane?.kind === "chat" ? { envId: pane.envId, threadId: pane.threadId } : null;
};

export const recentPaneIds = () => chatFocus();

export function recentlyFocusedChats(): Extract<WorkbenchPane, { kind: "chat" }>[] {
  return chatFocus().flatMap((id) => {
    const pane = panesSignal().find((entry) => entry.id === id);
    return pane?.kind === "chat" ? [pane] : [];
  });
}

export const selectedFile = () => workbenchFile();
export const fileLineTarget = (path: string) => fileTargets().get(path);
export const canFileBack = () => fileBack().length > 0;
export const canFileForward = () => fileForward().length > 0;
export const recentFiles = () => fileRecent();
export const workbenchIsMaximized = () => panelOpen() && workbenchMaximized();
export const canReopenPane = () => closedPanes().some((entry) => entry.threadId === workbenchOwner());

const isText = (value: unknown): value is string => typeof value === "string";
const isTextList = (value: unknown): value is string[] => Array.isArray(value) && value.every(isText);
const isStopList = (value: unknown): value is FileStop[] => Array.isArray(value) && value.every((stop) => stop === null || isText(stop));

function readPane(data: unknown): WorkbenchPane | undefined {
  if (!data || typeof data !== "object") return undefined;
  const pane: Partial<Record<string, unknown>> = data;
  const { kind } = pane;
  if (kind === "changes") return { id: "changes", kind };
  if (kind === "files") return { id: "files", kind };
  if (kind === "history") return { id: "history", kind };
  if (kind === "linked") return { id: "linked", kind };
  if (kind === "crew") return { id: "crew", kind };
  if (kind === "pr" && isText(pane.url) && typeof pane.number === "number" && Number.isSafeInteger(pane.number) && pane.number > 0) {
    return { id: `pr:${pane.url}`, kind, url: pane.url, number: pane.number,
      stackAnchor: isText(pane.stackAnchor) ? pane.stackAnchor : undefined,
      issueAnchor: isText(pane.issueAnchor) ? pane.issueAnchor : undefined };
  }
  if (kind === "issue" && isText(pane.url) && isText(pane.displayKey)) {
    return { id: `issue:${pane.url}`, kind, url: pane.url, displayKey: pane.displayKey };
  }
  if (kind === "render" && isText(pane.envId) && isText(pane.threadId) && isText(pane.attachmentId) && isText(pane.title)) {
    return { id: `render:${pane.attachmentId}`, kind, envId: pane.envId, threadId: pane.threadId, attachmentId: pane.attachmentId, title: pane.title };
  }
  if (kind === "file" && isText(pane.path) && typeof pane.preview === "boolean") return { id: `file:${pane.path}`, kind, path: pane.path, preview: pane.preview };
  if (kind === "chat" && isText(pane.envId) && isText(pane.threadId)) return { id: `chat:${pane.threadId}`, kind, envId: pane.envId, threadId: pane.threadId };
  return undefined;
}

function readThreadWorkbench(data: unknown): ThreadWorkbenchState | undefined {
  if (!data || typeof data !== "object") return undefined;
  const saved: Partial<Record<keyof ThreadWorkbenchState, unknown>> = data;
  if (!Array.isArray(saved.panes)) return undefined;
  const panes = saved.panes.map(readPane);
  if (!panes.every((pane) => pane !== undefined)) return undefined;
  const { activeId, chatFocus: focus, open, maximized, back, forward, recent } = saved;
  if (!(activeId === null || isText(activeId)) || !isTextList(focus) || typeof open !== "boolean" || typeof maximized !== "boolean") return undefined;
  if (!isStopList(back) || !isStopList(forward) || !isTextList(recent)) return undefined;
  return { panes, activeId, chatFocus: focus, open, maximized, back, forward, recent };
}

function readSavedWorkbenches(data: unknown): Map<string, ThreadWorkbenchState> | undefined {
  if (!Array.isArray(data)) return undefined;
  const entries = data.map((entry): [string, ThreadWorkbenchState] | undefined => {
    if (!Array.isArray(entry) || !isText(entry[0])) return undefined;
    const state = readThreadWorkbench(entry[1]);
    const key = entry[0].includes("/") ? entry[0] : threadKey({ envId: LOCAL, threadId: entry[0] });
    return state && [key, state];
  });
  return entries.every((entry) => entry !== undefined) ? new Map(entries) : undefined;
}

function storable(state: ThreadWorkbenchState): ThreadWorkbenchState {
  const panes = state.panes.filter((pane) => pane.kind !== "terminal" && pane.kind !== "browser");
  const activeId = panes.some((pane) => pane.id === state.activeId) ? state.activeId : panes[0]?.id ?? null;
  return { ...state, panes, activeId, chatFocus: state.chatFocus.filter((id) => id.startsWith("chat:")), open: state.open && panes.length > 0, maximized: state.maximized && panes.length > 0 };
}

function snapshot(): ThreadWorkbenchState {
  return { panes: panesSignal(), activeId: activePaneId(), chatFocus: chatFocus(), open: panelOpen(), maximized: workbenchMaximized(), back: fileBack(), forward: fileForward(), recent: fileRecent() };
}

function saveThreadWorkbench() {
  dismissTools();
  const threadId = displayedOwner;
  if (!threadId) return;
  const state = snapshot();
  workbenchByThread.update((current) => {
    const next = new Map(current);
    next.delete(threadId);
    return next.set(threadId, state);
  });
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
  if (id && panesSignal().some((pane) => pane.id === id && (pane.kind === "chat" || pane.kind === "terminal" || pane.kind === "browser"))) {
    chatFocus.update((historical) => recordChatFocus(historical, id));
  }
  activePaneId.set(id);
}

function openWorkbenchPane(pane: WorkbenchPane, targetThreadId?: string | null) {
  const current = workbenchOwner();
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
  if (displayedOwner !== owner) restoreWorkbenchForThread(owner);
  panesSignal.set(insertPane(panesSignal(), pane, activePaneId()));
  focusPane(pane.id);
  panelOpen.set(true);
  saveThreadWorkbench();
}

const simplePanes = {
  changes: { id: "changes", kind: "changes" },
  files: { id: "files", kind: "files" },
  history: { id: "history", kind: "history" },
  linked: { id: "linked", kind: "linked" },
  crew: { id: "crew", kind: "crew" },
} as const satisfies Record<string, WorkbenchPane>;

export function openWorkbench(kind: keyof typeof simplePanes, file?: string) {
  if (kind === "changes") workbenchFile.set(file ?? null);
  openWorkbenchPane(simplePanes[kind]);
}

export function openThreadPullRequests(thread: ThreadView) {
  const [only] = thread.pullRequests;
  if (only && thread.pullRequests.length === 1) openPullRequest(thread, only);
  else openWorkbenchPane(simplePanes.linked, threadKey(thread));
}

export function openPullRequest(thread: ThreadRef, pr: Pick<PullRequestView, "url" | "number">, stackAnchor?: string, issueAnchor?: string) {
  openWorkbenchPane({ id: `pr:${pr.url}`, kind: "pr", url: pr.url, number: pr.number, stackAnchor, issueAnchor }, threadKey(thread));
}

export function openIssue(thread: ThreadRef, issue: ThreadIssueView) {
  openWorkbenchPane({ id: `issue:${issue.url}`, kind: "issue", url: issue.url, displayKey: issue.displayKey }, threadKey(thread));
}

function stopOf(pane: WorkbenchPane | null): FileStop | undefined {
  if (pane?.kind === "file") return pane.path;
  if (pane?.kind === "files") return null;
  return undefined;
}

const activeFileStop = (): FileStop | undefined => stopOf(activeWorkbenchPane());

function reusableSlot(panes: WorkbenchPane[], activeId: string | null): string | undefined {
  const active = panes.find((pane) => pane.id === activeId);
  if (active && (active.kind === "files" || (active.kind === "file" && active.preview))) return active.id;
  return panes.find((pane) => pane.kind === "file" && pane.preview)?.id;
}

function placeFile(panes: WorkbenchPane[], activeId: string | null, path: string, pinned: boolean): WorkbenchPane[] {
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
  saveThreadWorkbench();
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
  saveThreadWorkbench();
}

function showStop(stop: FileStop) {
  if (stop === null) showFilesHome();
  else showFile(stop, false);
}

export function openFileInWorkbench(path: string, line?: number, pinned = false) {
  if (!workbenchOwner()) return;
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
  saveThreadWorkbench();
}

export function openRenderedPage(thread: ThreadRef, attachmentId: string, title: string) {
  openWorkbenchPane({ id: `render:${attachmentId}`, kind: "render", envId: thread.envId, threadId: thread.threadId, attachmentId, title });
}

export type BrowserPane = Extract<WorkbenchPane, { kind: "browser" }>;

export function browserPane(ref: ThreadRef, tabId: string): BrowserPane {
  return { id: `web:${ref.envId}:${tabId}`, kind: "browser", tabId, envId: ref.envId, threadId: ref.threadId };
}

export function putBrowserPane(pane: BrowserPane, focus: boolean, siblings?: BrowserPane[]) {
  if (siblings?.length) {
    const ids = new Set(panesSignal().map((entry) => entry.id));
    const missing = siblings.filter((entry) => !ids.has(entry.id));
    if (missing.length) panesSignal.set([...panesSignal(), ...missing]);
  }
  if (focus) return openWorkbenchPane(pane);
  if (panesSignal().some((entry) => entry.id === pane.id)) return;
  panesSignal.set(insertPane(panesSignal(), pane, activePaneId()));
  saveThreadWorkbench();
}

export function openTerminalPane(terminalId: string) {
  openWorkbenchPane({ id: `term:${terminalId}`, kind: "terminal", terminalId });
}

export function replaceTerminalPane(oldId: string, newId: string) {
  const from = `term:${oldId}`;
  const to: WorkbenchPane = { id: `term:${newId}`, kind: "terminal", terminalId: newId };
  panesSignal.set(panesSignal().map((pane) => (pane.id === from ? to : pane)));
  if (activePaneId() === from) activePaneId.set(to.id);
  saveThreadWorkbench();
}

export function openSideChat(threadId: string, envId: string, parentThreadId?: string | null) {
  openWorkbenchPane({ id: `chat:${threadId}`, kind: "chat", envId, threadId }, parentThreadId ? threadKey({ envId, threadId: parentThreadId }) : null);
}

export function selectWorkbenchPane(id: string) {
  if (!panesSignal().some((pane) => pane.id === id)) return;
  focusPane(id);
  panelOpen.set(true);
  saveThreadWorkbench();
}

function remember(panes: WorkbenchPane[]) {
  const threadId = workbenchOwner();
  if (!threadId) return;
  const kept = panes.filter((pane) => pane.kind !== "terminal" && pane.kind !== "browser");
  if (kept.length === 0) return;
  closedPanes.update((current) => [...current, ...kept.map((pane) => ({ threadId, pane }))].slice(-MAX_CLOSED));
}

export function removePanes(ids: Set<string>) {
  const panes = panesSignal();
  const removed = panes.filter((pane) => ids.has(pane.id));
  if (removed.length === 0) return;
  remember(removed);
  chatFocus.update((historical) => historical.filter((id) => !ids.has(id)));
  const next = panes.filter((pane) => !ids.has(pane.id));
  const active = activePaneId();
  const first = next[0];
  if (!first) {
    panesSignal.set([]);
    activePaneId.set(null);
    panelOpen.set(false);
    workbenchMaximized.set(false);
    saveThreadWorkbench();
    return;
  }
  let nextActive = active;
  if (active === null || ids.has(active)) {
    const index = panes.findIndex((pane) => pane.id === active);
    const before = panes.slice(0, Math.max(index, 0)).reverse().find((pane) => !ids.has(pane.id));
    nextActive = (before ?? first).id;
  }
  panesSignal.set(next);
  focusPane(nextActive);
  saveThreadWorkbench();
}

export function closeWorkbenchPane(id?: string) {
  const target = id ?? activePaneId();
  if (target) removePanes(new Set([target]));
}

export function reopenClosedPane() {
  const threadId = workbenchOwner();
  const stack = closedPanes();
  const index = stack.findLastIndex((closed) => closed.threadId === threadId);
  const entry = stack[index];
  if (!entry) return;
  closedPanes.set([...stack.slice(0, index), ...stack.slice(index + 1)]);
  openWorkbenchPane(entry.pane);
}

export function forgetPane(id: string) {
  const owner = workbenchOwner();
  closedPanes.update((current) => current.filter((entry) => entry.threadId !== owner || entry.pane.id !== id));
}

export function hideWorkbench() {
  panelOpen.set(false);
  workbenchMaximized.set(false);
  saveThreadWorkbench();
}

function showWorkbench() {
  if (panelOpen()) return;
  const panes = panesSignal();
  const first = panes[0];
  if (first && !panes.some((pane) => pane.id === activePaneId())) focusPane(first.id);
  panelOpen.set(true);
  saveThreadWorkbench();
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

export function toggleWorkbenchMaximized() {
  if (!panelOpen()) showWorkbench();
  workbenchMaximized.update((current) => !current);
  saveThreadWorkbench();
}

export function restoreWorkbenchForThread(threadId: string | null) {
  dismissTools();
  workbenchFile.set(null);
  fileTargets.set(new Map());
  displayedOwner = threadId;
  const saved = threadId ? workbenchByThread().get(threadId) : undefined;
  panesSignal.set(saved?.panes ?? []);
  activePaneId.set(saved?.activeId ?? null);
  chatFocus.set(saved?.chatFocus ?? []);
  panelOpen.set(saved?.open ?? false);
  workbenchMaximized.set(saved?.maximized ?? false);
  fileBack.set(saved?.back ?? []);
  fileForward.set(saved?.forward ?? []);
  fileRecent.set(saved?.recent ?? []);
}
