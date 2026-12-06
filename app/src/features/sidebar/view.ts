import { signal, Storage } from "nsh";
import { isCompact } from "../../ui/layout";
import { approvalsFor, currentThreadId, type ThreadStatus, type ThreadView } from "../../store/client";
import { draftOf } from "../shell/state";

export type Grouping = "workspace" | "none";
export type Ordering = "updated" | "created";
export type ShowCount = "five" | "ten" | "all";
export type RowState = "attention" | "error" | "unread" | "working" | "draft" | "done";

export const rowStates: RowState[] = ["attention", "error", "unread", "working", "draft", "done"];

export type SidebarView = {
  grouping: Grouping;
  ordering: Ordering;
  show: ShowCount;
  hidden: RowState[];
  archived: boolean;
};

type Seen = { since: number; threads: Record<string, number> };

const viewKey = "sidebar.view";
const seenKey = "sidebar.seen";
const collapsedKey = "sidebar.collapsed";
const foldedKey = "sidebar.folded";
const widthKey = "sidebar.width";

export const SIDEBAR_MIN_WIDTH = 240;
export const SIDEBAR_MAX_WIDTH = 480;

export const defaultView: SidebarView = { grouping: "workspace", ordering: "updated", show: "five", hidden: [], archived: false };

const viewState = signal<SidebarView>(defaultView);
const seenState = signal<Seen>({ since: Date.now(), threads: {} });
const collapsedState = signal(false);
const foldedState = signal<string[]>([]);
const widthState = signal<number | null>(null);
let seenLoaded = false;

export const sidebarView = () => viewState();
export const sidebarCollapsed = () => collapsedState();
export const sidebarWidth = () => widthState() ?? (isCompact() ? SIDEBAR_MIN_WIDTH : 260);

function clampWidth(width: number): number {
  return Math.round(Math.max(SIDEBAR_MIN_WIDTH, Math.min(SIDEBAR_MAX_WIDTH, width)));
}

export function setSidebarWidth(width: number) {
  const next = clampWidth(width);
  widthState.set(next);
  Storage.setItem(widthKey, String(next)).catch(() => {});
}

export function setSidebarCollapsed(collapsed: boolean) {
  collapsedState.set(collapsed);
  Storage.setItem(collapsedKey, collapsed ? "1" : "0").catch(() => {});
}

export const isFolded = (threadId: string) => foldedState().includes(threadId);

export function toggleFolded(threadId: string) {
  foldedState.update((current) => (current.includes(threadId) ? current.filter((id) => id !== threadId) : [...current, threadId]));
  Storage.setItem(foldedKey, JSON.stringify(foldedState())).catch(() => {});
}

function parseFolded(raw: string | null): string[] {
  if (!raw) return [];
  try {
    const data: unknown = JSON.parse(raw);
    return Array.isArray(data) ? data.filter((entry): entry is string => typeof entry === "string") : [];
  } catch {
    return [];
  }
}

function saveView() {
  Storage.setItem(viewKey, JSON.stringify(viewState())).catch(() => {});
}

function saveSeen() {
  if (!seenLoaded) return;
  Storage.setItem(seenKey, JSON.stringify(seenState())).catch(() => {});
}

export function setSidebarView(change: Partial<SidebarView>) {
  viewState.update((current) => ({ ...current, ...change }));
  saveView();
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

export function visibleLimit(): number {
  switch (viewState().show) {
    case "ten":
      return 10;
    case "all":
      return Number.POSITIVE_INFINITY;
    default:
      return 5;
  }
}

function parseView(raw: string | null): SidebarView {
  if (!raw) return defaultView;
  try {
    const data = JSON.parse(raw) as Partial<SidebarView>;
    return {
      grouping: data.grouping === "none" ? "none" : "workspace",
      ordering: data.ordering === "created" ? "created" : "updated",
      show: data.show === "ten" || data.show === "all" ? data.show : "five",
      hidden: Array.isArray(data.hidden) ? data.hidden.filter((entry): entry is RowState => rowStates.includes(entry as RowState)) : [],
      archived: data.archived === true,
    };
  } catch {
    return defaultView;
  }
}

function parseSeen(raw: string | null): Seen {
  const fresh = { since: Date.now(), threads: {} };
  if (!raw) return fresh;
  try {
    const data = JSON.parse(raw) as Partial<Seen>;
    if (typeof data.since !== "number" || !data.threads || typeof data.threads !== "object") return fresh;
    return { since: data.since, threads: data.threads };
  } catch {
    return fresh;
  }
}

export async function restoreSidebar() {
  const [view, seen, collapsed, folded, width] = await Promise.all([
    Storage.getItem(viewKey).catch(() => null),
    Storage.getItem(seenKey).catch(() => null),
    Storage.getItem(collapsedKey).catch(() => null),
    Storage.getItem(foldedKey).catch(() => null),
    Storage.getItem(widthKey).catch(() => null),
  ]);
  viewState.set(parseView(view));
  collapsedState.set(collapsed === "1");
  const savedWidth = Number(width);
  if (width && Number.isFinite(savedWidth)) widthState.set(clampWidth(savedWidth));
  foldedState.set(parseFolded(folded));
  const restored = parseSeen(seen);
  seenState.update((current) => ({ since: restored.since, threads: { ...restored.threads, ...current.threads } }));
  seenLoaded = true;
  saveSeen();
}

export function markSeen(thread: ThreadView) {
  const seen = seenState();
  if (seen.threads[thread.threadId] === thread.updatedAt) return;
  seenState.set({ since: seen.since, threads: { ...seen.threads, [thread.threadId]: thread.updatedAt } });
  saveSeen();
}

export function markUnread(thread: ThreadView) {
  const seen = seenState();
  seenState.set({ since: seen.since, threads: { ...seen.threads, [thread.threadId]: -1 } });
  saveSeen();
}

export function markAllRead() {
  seenState.set({ since: Date.now(), threads: {} });
  saveSeen();
}

export function isUnread(thread: ThreadView): boolean {
  if (currentThreadId() === thread.threadId) return false;
  const seen = seenState();
  const mark = seen.threads[thread.threadId] ?? seen.since;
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
  if (approvalsFor(thread.threadId).length > 0) return "attention";
  const fromStatus = statusState[thread.status];
  if (fromStatus) return fromStatus;
  if (isUnread(thread)) return "unread";
  if (draftOf(thread.threadId).trim().length > 0) return "draft";
  return "done";
}

export function childrenOf(root: ThreadView, all: ThreadView[]): ThreadView[] {
  return all.filter((thread) => thread.parentThreadId === root.threadId && thread.envId === root.envId && thread.creationSource !== "sideChat");
}

export function withChildren(roots: ThreadView[], all: ThreadView[]): ThreadView[] {
  return roots.flatMap((root) => (isFolded(root.threadId) ? [root] : [root, ...childrenOf(root, all)]));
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
