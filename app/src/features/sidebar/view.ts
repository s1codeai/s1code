import { signal, Storage } from "nsh";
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

export const defaultView: SidebarView = { grouping: "workspace", ordering: "updated", show: "five", hidden: [], archived: false };

const viewState = signal<SidebarView>(defaultView);
const seenState = signal<Seen>({ since: Date.now(), threads: {} });
const collapsedState = signal(false);
let seenLoaded = false;

export const sidebarView = () => viewState();
export const sidebarCollapsed = () => collapsedState();

export function setSidebarCollapsed(collapsed: boolean) {
  collapsedState.set(collapsed);
  Storage.setItem(collapsedKey, collapsed ? "1" : "0").catch(() => {});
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
  const [view, seen, collapsed] = await Promise.all([
    Storage.getItem(viewKey).catch(() => null),
    Storage.getItem(seenKey).catch(() => null),
    Storage.getItem(collapsedKey).catch(() => null),
  ]);
  viewState.set(parseView(view));
  collapsedState.set(collapsed === "1");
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

export function sortThreads(list: ThreadView[]): ThreadView[] {
  const key = viewState().ordering === "created" ? "createdAt" : "updatedAt";
  return [...list].sort((a, b) => b[key] - a[key]);
}

export function passesFilter(thread: ThreadView): boolean {
  if (thread.archived && !viewState().archived) return false;
  return !viewState().hidden.includes(rowState(thread));
}
