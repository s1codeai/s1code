import { batch, computed, signal, type Signal } from "nsh";
import { splitFits, toolPanel } from "./layout";
import { json, persisted } from "../lib/persisted";
import type { FileSubject } from "../store/assets";
import { currentEnvId, currentThreadId } from "../store/selection";
import { LOCAL, threadKey } from "../store/session";
import type { ModelSelectionView, PermissionMode, PullRequestView, ThreadIssueView, ThreadRef, ThreadView } from "../store/types";
import { isNarrow } from "../ui/layout";

type Opening = { kind: "terminal"; terminalId: null; write: (text: string) => void; born?: number };

type SideDraftFields = {
  kind: "chat"; threadId: null; envId: string; draftKey: string;
  launch: Signal<string | null>;
  model: Signal<ModelSelectionView | undefined>;
  permission: Signal<PermissionMode | undefined>;
  focused: Signal<boolean>;
};

export type BrowserLocation = { envId: string; url: string; title: string; file?: string };

export type WorkbenchPane =
  | ((Opening | SideDraftFields) & { id: `pending:${number}` })
  | { id: "changes"; kind: "changes" }
  | { id: "files"; kind: "files" }
  | { id: "history"; kind: "history" }
  | { id: "linked"; kind: "linked" }
  | { id: "crew"; kind: "crew" }
  | { id: `pr:${string}`; kind: "pr"; url: string; number: number; stackAnchor?: string; issueAnchor?: string }
  | { id: `issue:${string}`; kind: "issue"; url: string; displayKey: string }
  | { id: `file:${string}`; kind: "file"; path: string; preview: boolean; asset?: FileSubject; source?: boolean; gallery?: FileSubject[] }
  | { id: `render:${string}`; kind: "render"; envId: string; threadId: string; attachmentId: string; title: string }
  | { id: `web:${string}`; kind: "browser"; envId: string; threadId: string; tabId: string; incognito: boolean; asset?: FileSubject; location: Signal<BrowserLocation> }
  | { id: `term:${string}`; kind: "terminal"; terminalId: string; viewKey?: string; born?: number }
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
type ChangeTarget = string | { firstConflict: true };
const workbenchFile = signal<ChangeTarget | null>(null);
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

export type OwnPage = {
  holds: (chat: string) => boolean;
  open: (chat: string, pane: WorkbenchPane) => void;
  family: (chat: string) => ThreadView[];
};
const ownPage = signal<OwnPage | null>(null);
export function setOwnPage(page: OwnPage) {
  ownPage.set(page);
  return () => ownPage.update((current) => (current === page ? null : current));
}

const held = (chat: string) => ownPage()?.holds(chat) === true;
export const hasWorkbench = (chat: ThreadRef) => !held(threadKey(chat));

function shownChat() {
  const envId = currentEnvId();
  const threadId = currentThreadId();
  return envId && threadId ? { envId, threadId } : null;
}

export const linkHolders = (chat: ThreadView): ThreadView[] => (hasWorkbench(chat) ? [chat] : ownPage()?.family(threadKey(chat)) ?? []);

export const showsOwnPage = () => {
  const chat = shownChat();
  return chat !== null && !hasWorkbench(chat);
};

export const workbenchOwner = computed(() => {
  const chat = shownChat();
  return chat && hasWorkbench(chat) ? threadKey(chat) : null;
});

export const workbenchChoice = (thread: ThreadRef) => workbenchByThread().get(threadKey(thread));

export const activeWorkbenchPane = (): WorkbenchPane | null => {
  if (!panelOpen()) return null;
  const id = activePaneId();
  if (!id) return null;
  return panesSignal().find((pane) => pane.id === id) ?? null;
};

const floatingChat = signal<ThreadRef | null>(null);
export const showFloatingChat = (thread: ThreadRef | null) => floatingChat.set(thread);

export const activeSideChat = (): ThreadRef | null => {
  const floating = floatingChat();
  if (floating) return floating;
  const pane = activeWorkbenchPane();
  return pane?.kind === "chat" && pane.threadId ? { envId: pane.envId, threadId: pane.threadId } : null;
};

export const recentPaneIds = () => chatFocus();

export function recentlyFocusedChats(): Extract<WorkbenchPane, { kind: "chat" }>[] {
  return chatFocus().flatMap((id) => {
    const pane = panesSignal().find((entry) => entry.id === id);
    return pane?.kind === "chat" ? [pane] : [];
  });
}

export const selectedFile = () => workbenchFile();
export const clearSelectedFile = () => workbenchFile.set(null);
export const fileLineTarget = (path: string) => fileTargets().get(path);
export const clearFileLine = (path: string) => setFileLine(path, undefined);

function setFileLine(path: string, line: number | undefined) {
  fileTargets.update((current) => {
    const next = new Map(current);
    if (line === undefined) next.delete(path);
    else next.set(path, line);
    return next;
  });
}
export const canFileBack = () => fileBack().length > 0;
export const canFileForward = () => fileForward().length > 0;
export const recentFiles = () => fileRecent();
export const workbenchIsMaximized = () => panelOpen() && workbenchMaximized();

export function workbenchOverlay() {
  if (!panelOpen() || splitFits()) return undefined;
  return isNarrow() || workbenchMaximized() ? "full" : "edge";
}

export const workbenchCoversChat = () => workbenchIsMaximized() || workbenchOverlay() !== undefined;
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

const RETIRED_KIND = "workstream";
const isRetired = (pane: unknown) => !!pane && typeof pane === "object" && "kind" in pane && pane.kind === RETIRED_KIND;
const retired = new Map<string, boolean>();
export const retiredWorkbenches = (): ReadonlyMap<string, boolean> => retired;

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
  const entries = data.flatMap((entry): ([string, ThreadWorkbenchState] | undefined)[] => {
    if (!Array.isArray(entry) || !isText(entry[0])) return [undefined];
    const key = entry[0].includes("/") ? entry[0] : threadKey({ envId: LOCAL, threadId: entry[0] });
    if (Array.isArray(entry[1]?.panes) && entry[1].panes.some(isRetired)) {
      retired.set(key, entry[1].open === true);
      return [];
    }
    const state = readThreadWorkbench(entry[1]);
    return [state && [key, state]];
  });
  return entries.every((entry) => entry !== undefined) ? new Map(entries) : undefined;
}

function durable(pane: WorkbenchPane) {
  return !(pane.kind === "file" && pane.asset) && pane.kind !== "terminal" && pane.kind !== "browser" && (pane.kind !== "chat" || pane.threadId !== null);
}

function storable(state: ThreadWorkbenchState): ThreadWorkbenchState {
  const panes = state.panes.filter(durable);
  const activeId = panes.some((pane) => pane.id === state.activeId) ? state.activeId : panes[0]?.id ?? null;
  return { ...state, panes, activeId, chatFocus: state.chatFocus.filter((id) => id.startsWith("chat:")), open: state.open && panes.length > 0, maximized: state.maximized && panes.length > 0 };
}

function snapshot(): ThreadWorkbenchState {
  return { panes: panesSignal(), activeId: activePaneId(), chatFocus: chatFocus(), open: panelOpen(), maximized: workbenchMaximized(), back: fileBack(), forward: fileForward(), recent: fileRecent() };
}

function saveWorkbench(threadId: string, state: ThreadWorkbenchState) {
  workbenchByThread.update((current) => {
    const next = new Map(current);
    next.delete(threadId);
    return next.set(threadId, state);
  });
}

function saveThreadWorkbench() {
  toolPanel.set(null);
  if (displayedOwner) saveWorkbench(displayedOwner, snapshot());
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
  const shown = shownChat();
  const current = shown && threadKey(shown);
  const owner = targetThreadId ?? current;
  if (!owner) return;
  if (held(owner)) return ownPage()?.open(owner, pane);
  slidingOut = false;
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

export function openWorkbench(kind: keyof typeof simplePanes, file?: ChangeTarget) {
  if (kind === "changes") workbenchFile.set(file ?? null);
  openWorkbenchPane(simplePanes[kind]);
}

export const openLinked = (thread: ThreadRef) => openWorkbenchPane(simplePanes.linked, threadKey(thread));

export function openThreadPullRequests(thread: ThreadView) {
  const [only] = thread.pullRequests;
  if (only && thread.pullRequests.length === 1) openPullRequest(thread, only);
  else openLinked(thread);
}

export function openPullRequest(thread: ThreadRef, pr: Pick<PullRequestView, "url" | "number">, stackAnchor?: string, issueAnchor?: string) {
  openWorkbenchPane({ id: `pr:${pr.url}`, kind: "pr", url: pr.url, number: pr.number, stackAnchor, issueAnchor }, threadKey(thread));
}

export function openIssue(thread: ThreadRef, issue: ThreadIssueView) {
  openWorkbenchPane({ id: `issue:${issue.url}`, kind: "issue", url: issue.url, displayKey: issue.displayKey }, threadKey(thread));
}

function stopOf(pane: WorkbenchPane | null): FileStop | undefined {
  if (pane?.kind === "file" && !pane.asset) return pane.path;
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
  const chat = shownChat();
  if (!chat) return;
  if (!hasWorkbench(chat)) return openAssetPanel({ kind: "workspace", ...chat, path, line });
  setFileLine(path, line);
  recordStop(path);
  showFile(path, pinned);
}

export function openAssetPanel(asset: FileSubject, source = false, gallery?: FileSubject[]) {
  const path = asset.kind === "attachment" ? asset.attachment.name : asset.path;
  const key = asset.kind === "attachment" ? asset.attachment.id : asset.path;
  const id = JSON.stringify([asset.envId, asset.threadId, asset.kind, key, source]);
  openWorkbenchPane({ id: `file:asset:${id}`, kind: "file", path, asset, source, gallery, preview: false });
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

let nextTab = 0;

export function browserPane(ref: ThreadRef, url: string, incognito: boolean): BrowserPane {
  const tabId = `web_local_${Date.now()}_${++nextTab}`;
  return { id: `web:${ref.envId}:${tabId}`, kind: "browser", tabId, envId: ref.envId, threadId: ref.threadId,
    incognito, location: signal<BrowserLocation>({ envId: ref.envId, url, title: "" }) };
}

export const workbenchHolds = (id: string) => [...workbenchByThread().values()].some((state) => state.panes.some((pane) => pane.id === id));

export const openBrowserPane = (pane: BrowserPane) => openWorkbenchPane(pane);

export function terminalPane(terminalId: string): WorkbenchPane {
  return { id: `term:${terminalId}`, kind: "terminal", terminalId };
}

export function sideChatPane(threadId: string, envId: string): WorkbenchPane {
  return { id: `chat:${threadId}`, kind: "chat", envId, threadId };
}

export function openSideChat(threadId: string, envId: string, parentThreadId?: string | null, parentEnvId = envId) {
  openWorkbenchPane(sideChatPane(threadId, envId), parentThreadId ? threadKey({ envId: parentEnvId, threadId: parentThreadId }) : null);
}

export function selectWorkbenchPane(id: string) {
  if (!panesSignal().some((pane) => pane.id === id)) return;
  focusPane(id);
  panelOpen.set(true);
  saveThreadWorkbench();
}

function reopenable(pane: WorkbenchPane) {
  if (pane.kind !== "browser") return durable(pane);
  const { url, file } = pane.location();
  return !!pane.asset || (!pane.incognito && !!(url || file));
}

function remember(panes: WorkbenchPane[]) {
  const threadId = workbenchOwner();
  if (!threadId) return;
  const kept = panes.filter(reopenable);
  if (kept.length === 0) return;
  closedPanes.update((current) => [...current, ...kept.map((pane) => ({ threadId, pane }))].slice(-MAX_CLOSED));
}

function putTabs(owner: string, state: ThreadWorkbenchState) {
  batch(() => {
    if (displayedOwner === owner) {
      panesSignal.set(state.panes);
      activePaneId.set(state.activeId);
      chatFocus.set(state.chatFocus);
      panelOpen.set(state.open);
      workbenchMaximized.set(state.maximized);
    }
    saveWorkbench(owner, state);
  });
}

function withoutPanes(state: ThreadWorkbenchState, ids: ReadonlySet<string>): ThreadWorkbenchState {
  const panes = state.panes.filter((pane) => !ids.has(pane.id));
  let activeId = state.activeId;
  if (activeId === null || ids.has(activeId)) {
    const index = state.panes.findIndex((pane) => pane.id === activeId);
    const before = state.panes.slice(0, Math.max(index, 0)).findLast((pane) => !ids.has(pane.id));
    activeId = (before ?? panes[0])?.id ?? null;
  }
  const focus = state.chatFocus.filter((id) => !ids.has(id));
  return {
    ...state, panes, activeId, chatFocus: activeId && focus.includes(activeId) ? recordChatFocus(focus, activeId) : focus,
    open: state.open && !!activeId, maximized: state.maximized && !!activeId,
  };
}

export function removePanes(ids: ReadonlySet<string>) {
  const owner = displayedOwner;
  const removed = panesSignal().filter((pane) => ids.has(pane.id));
  if (!owner || removed.length === 0) return;
  const before = snapshot();
  const after = withoutPanes(before, ids);
  batch(() => {
    remember(removed);
    toolPanel.set(null);
    putTabs(owner, after);
  });
  return (pane: WorkbenchPane) => {
    const current = workbenchByThread().get(owner);
    if (!current || current.panes.some((other) => other.id === pane.id)) return;
    const panes = [...current.panes];
    panes.splice(before.panes.indexOf(pane), 0, pane);
    const restoreFocus = current === after && before.activeId === pane.id;
    const activeId = restoreFocus || !current.activeId ? pane.id : current.activeId;
    putTabs(owner, {
      ...current, panes, activeId,
      open: restoreFocus || current.open, maximized: restoreFocus ? before.maximized : current.maximized,
      chatFocus: restoreFocus ? recordChatFocus(current.chatFocus, pane.id) : [...current.chatFocus, pane.id],
    });
  };
}

export const paneViewKey = (pane: WorkbenchPane) => "viewKey" in pane ? pane.viewKey ?? pane.id : pane.id;

export function replacePane(owner: string, id: string, target?: WorkbenchPane) {
  const state = workbenchByThread().get(owner);
  const from = state?.panes.find((entry) => entry.id === id);
  if (!state || !from) return false;
  if (!target) {
    putTabs(owner, withoutPanes(state, new Set([id])));
    return true;
  }
  const kept = target.kind === "terminal" && from.kind === "terminal" ? { ...target, born: from.born } : target;
  const to = kept.kind === "terminal" && kept.terminalId !== null
    ? { ...kept, viewKey: paneViewKey(from) } : kept;
  const existing = new Set(state.panes.map((pane) => pane.id));
  const replacements = existing.has(to.id) ? [] : [to];
  const panes = state.panes.flatMap((pane) => pane.id === id ? replacements : [pane]);
  const activeId = state.activeId === id ? to.id : state.activeId;
  const chatFocus = [...new Set(state.chatFocus.map((entry) => entry === id ? to.id : entry))];
  putTabs(owner, { ...state, panes, activeId, chatFocus });
  return true;
}

let nextOpening = 0;

export const holdsPane = (owner: string, id: string) => workbenchByThread().get(owner)?.panes.some((pane) => pane.id === id) === true;

export type SideDraftPane = Extract<WorkbenchPane, { kind: "chat"; threadId: null }>;

export function openSideDraftPane(owner: string, envId: string, draftKey: string): SideDraftPane {
  const pane: SideDraftPane = {
    id: `pending:${++nextOpening}`, kind: "chat", threadId: null, envId, draftKey,
    launch: signal<string | null>(null), model: signal<ModelSelectionView | undefined>(undefined),
    permission: signal<PermissionMode | undefined>(undefined), focused: signal(false),
  };
  openWorkbenchPane(pane, owner);
  return pane;
}

export function startWorkbenchPane(owner: string, opening: Opening, replaceId?: string) {
  const id = `pending:${++nextOpening}` as const;
  if (replaceId) replacePane(owner, replaceId, { ...opening, id });
  else openWorkbenchPane({ ...opening, born: nextOpening, id }, owner);
  return {
    present: () => holdsPane(owner, id),
    finish: (pane?: WorkbenchPane) => replacePane(owner, id, pane),
  };
}

export function orderPanes(ids: readonly string[]) {
  const panes = panesSignal();
  const next = ids.flatMap((id) => panes.find((pane) => pane.id === id) ?? []);
  if (next.length !== panes.length) return;
  batch(() => {
    panesSignal.set(next);
    saveThreadWorkbench();
  });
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

type SlideOut = () => Promise<unknown> | undefined;
let slideOut: SlideOut | undefined;
let slidingOut = false;

export function slideOutWith(slide: SlideOut) {
  slideOut = slide;
  return () => { if (slideOut === slide) slideOut = undefined; };
}

function shutWorkbench() {
  slidingOut = false;
  batch(() => {
    panelOpen.set(false);
    workbenchMaximized.set(false);
    saveThreadWorkbench();
  });
}

export function hideWorkbench() {
  const owner = displayedOwner;
  const slid = slidingOut || !panelOpen() ? undefined : slideOut?.();
  if (!owner || !slid) return shutWorkbench();
  slidingOut = true;
  saveWorkbench(owner, { ...snapshot(), open: false, maximized: false });
  void slid.then(() => { if (slidingOut && displayedOwner === owner) shutWorkbench(); });
}

function showWorkbench() {
  if (panelOpen() || showsOwnPage()) return;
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
  if (showsOwnPage()) return;
  if (!panelOpen()) showWorkbench();
  workbenchMaximized.update((current) => !current);
  saveThreadWorkbench();
}

export function restoreWorkbenchForThread(threadId: string | null) {
  slidingOut = false;
  toolPanel.set(null);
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
