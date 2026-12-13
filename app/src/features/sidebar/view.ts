import { signal } from "nsh";
import { clamp } from "../../lib/collections";
import { flag, json, persisted, readStored, strings, writeStored, type Codec } from "../../lib/persisted";
import { isCompact } from "../../ui/layout";
import { approvalsFor, LOCAL, threadKey } from "../../store/session";
import { currentEnvId, currentThreadId } from "../../store/selection";
import type { ThreadStatus, ThreadView } from "../../store/types";
import { draftOf } from "../../shared/drafts";

export type Grouping = "workspace" | "none";
export type Ordering = "updated" | "created";
export type RowState = "attention" | "error" | "unread" | "working" | "waiting" | "draft" | "done";

export const rowStates: RowState[] = ["attention", "error", "unread", "working", "waiting", "draft", "done"];

type SidebarView = {
  grouping: Grouping;
  ordering: Ordering;
  hidden: RowState[];
  archived: boolean;
};

type Seen = { since: number; threads: Record<string, number> };

const seenKey = "sidebar.seen";
export const hiddenNavigationEntries = persisted("hidden-navigation-entries", [], strings);

export const SIDEBAR_MIN_WIDTH = 240;
export const SIDEBAR_MAX_WIDTH = 480;

const defaultView: SidebarView = { grouping: "workspace", ordering: "updated", hidden: [], archived: false };

const clampWidth = (width: number) => Math.round(clamp(width, SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH));

const widthCodec: Codec<number | null> = {
  parse: (raw) => (raw && Number.isFinite(Number(raw)) ? clampWidth(Number(raw)) : undefined),
  format: String,
};

function viewFrom(data: unknown): SidebarView {
  const saved: Partial<Record<keyof SidebarView, unknown>> = typeof data === "object" && data !== null ? data : {};
  const hidden = Array.isArray(saved.hidden) ? saved.hidden : [];
  return {
    grouping: saved.grouping === "none" ? "none" : "workspace",
    ordering: saved.ordering === "created" ? "created" : "updated",
    hidden: hidden.filter((entry): entry is RowState => rowStates.some((state) => state === entry)),
    archived: saved.archived === true,
  };
}

function foldedFrom(data: unknown): string[] {
  return Array.isArray(data) ? data.filter((entry): entry is string => typeof entry === "string") : [];
}

const viewState = persisted("sidebar.view", defaultView, json(viewFrom, defaultView));
const seenState = signal<Seen>({ since: Date.now(), threads: {} });
const collapsedState = persisted("sidebar.collapsed", false, flag);
const foldedState = persisted<string[]>("sidebar.folded", [], json(foldedFrom, []));
const widthState = persisted<number | null>("sidebar.width", null, widthCodec);
let seenLoaded = false;

export const sidebarView = () => viewState();
export const sidebarCollapsed = () => collapsedState();
export const sidebarWidth = () => widthState() ?? (isCompact() ? SIDEBAR_MIN_WIDTH : 260);

export const setSidebarWidth = (width: number) => widthState.set(clampWidth(width));
export const setSidebarCollapsed = (collapsed: boolean) => collapsedState.set(collapsed);

const sidebarThreadKey = (thread: ThreadView) => thread.envId === LOCAL ? thread.threadId : threadKey(thread);

export const isFolded = (thread: ThreadView) => foldedState().includes(sidebarThreadKey(thread));

export function toggleFolded(thread: ThreadView) {
  const key = sidebarThreadKey(thread);
  foldedState.update((current) => (current.includes(key) ? current.filter((id) => id !== key) : [...current, key]));
}

function saveSeen() {
  if (!seenLoaded) return;
  writeStored(seenKey, JSON.stringify(seenState())).catch(() => {});
}

export function setSidebarView(change: Partial<SidebarView>) {
  viewState.update((current) => ({ ...current, ...change }));
}

export function resetFilters() {
  setSidebarView({ hidden: [], archived: false });
}

export function filtersActive(): boolean {
  const view = viewState();
  return view.hidden.length > 0 || view.archived;
}

export function toggleHidden(state: RowState) {
  const hidden = viewState().hidden;
  setSidebarView({ hidden: hidden.includes(state) ? hidden.filter((entry) => entry !== state) : [...hidden, state] });
}

export const PROJECT_PREVIEW_COUNT = 7;

export type ThreadPreview = { shown: ThreadView[]; hidden: number; canShowLess: boolean };

export function previewThreads(roots: ThreadView[], showAll: boolean, isCurrent: (thread: ThreadView) => boolean): ThreadPreview {
  const tail = roots.slice(PROJECT_PREVIEW_COUNT);
  const hidden = tail.filter((thread) => !isCurrent(thread));
  const listsAll = showAll || hidden.length === 0;
  return {
    shown: listsAll ? roots : [...roots.slice(0, PROJECT_PREVIEW_COUNT), ...tail.filter(isCurrent)],
    hidden: listsAll ? 0 : hidden.length,
    canShowLess: showAll && hidden.length > 0,
  };
}

function parseSeen(raw: string | null): Seen {
  const fresh = { since: Date.now(), threads: {} };
  if (!raw) return fresh;
  try {
    const data: Partial<Seen> = JSON.parse(raw);
    if (typeof data.since !== "number" || !data.threads || typeof data.threads !== "object") return fresh;
    return { since: data.since, threads: data.threads };
  } catch {
    return fresh;
  }
}

export async function restoreSeen() {
  const restored = parseSeen(await readStored(seenKey));
  seenState.update((current) => ({ since: restored.since, threads: { ...restored.threads, ...current.threads } }));
  seenLoaded = true;
  saveSeen();
}

export function markSeen(thread: ThreadView) {
  const seen = seenState();
  const key = sidebarThreadKey(thread);
  if (seen.threads[key] === thread.updatedAt) return;
  seenState.set({ since: seen.since, threads: { ...seen.threads, [key]: thread.updatedAt } });
  saveSeen();
}

export function markUnread(thread: ThreadView) {
  const seen = seenState();
  seenState.set({ since: seen.since, threads: { ...seen.threads, [sidebarThreadKey(thread)]: -1 } });
  saveSeen();
}

export function markAllRead() {
  seenState.set({ since: Date.now(), threads: {} });
  saveSeen();
}

export function isUnread(thread: ThreadView): boolean {
  if (currentThreadId() === thread.threadId && currentEnvId() === thread.envId) return false;
  const seen = seenState();
  const mark = seen.threads[sidebarThreadKey(thread)] ?? seen.since;
  return thread.updatedAt > mark;
}

const statusState: Record<ThreadStatus, RowState | null> = {
  waitingApproval: "attention",
  failed: "error",
  interrupted: "error",
  running: "working",
  idle: null,
  completed: null,
  cancelled: null,
};

export function rowState(thread: ThreadView): RowState {
  if (approvalsFor(thread.threadId, thread.envId).length > 0) return "attention";
  const fromStatus = statusState[thread.status];
  if (fromStatus) return fromStatus;
  if (thread.backgroundWaiting) return "waiting";
  if (isUnread(thread)) return "unread";
  if (draftOf(thread).trim().length > 0) return "draft";
  return "done";
}

export function childrenOf(root: ThreadView, all: ThreadView[]): ThreadView[] {
  return all.filter((thread) => thread.parentThreadId === root.threadId && thread.envId === root.envId && thread.creationSource !== "sideChat");
}

export function withChildren(roots: ThreadView[], all: ThreadView[]): ThreadView[] {
  return roots.flatMap((root) => (isFolded(root) ? [root] : [root, ...childrenOf(root, all)]));
}

export function hiddenUrgency(children: ThreadView[]): RowState | null {
  const states = children.map(rowState);
  if (states.includes("attention")) return "attention";
  if (states.includes("error")) return "error";
  return null;
}

export function sortThreads(list: ThreadView[]): ThreadView[] {
  const key = viewState().ordering === "created" ? "createdAt" : "updatedAt";
  return [...list].sort((a, b) => b[key] - a[key]);
}

export function passesFilter(thread: ThreadView): boolean {
  if (thread.archived && !viewState().archived) return false;
  return !viewState().hidden.includes(rowState(thread));
}

export const listed = (threads: ThreadView[]) => threads.filter((thread) => !thread.pinned && passesFilter(thread));
