import { computed, lifecycle, signal } from "nsh";
import { formatAge } from "../../i18n/format";
import { clamp, groupBy, toggled } from "../../lib/collections";
import { devicePreference, flag, json, latestWrite, loadStored, persisted, strings, writeStored, type Codec } from "../../lib/persisted";
import type { FailureSlot } from "../../ui/failure";
import { isCompact } from "../../ui/layout";
import { moving, ROW_LEAVE_MS } from "../../ui/motion";
import { watch } from "../../lib/reactive";
import { later, pending } from "../../lib/timers";
import { isUnclaimed, launchOrigin, type Launch } from "../../store/launches";
import type { NewDraft } from "../../store/newDrafts";
import { allThreads, approvalsFor, indexThreads, isDone, LOCAL, movedCopy, parentOf, threadKey } from "../../store/session";
import { currentEnvId, currentThreadId } from "../../store/selection";
import type { ThreadRef, ThreadStatus, ThreadView } from "../../store/types";
import { draftOf } from "../../shared/drafts";
import { renamingId } from "../../shared/rename";
import { logProblem } from "../../lib/problems";

export type Grouping = "workspace" | "none";
export type Ordering = "updated" | "created";
export type RowState = "attention" | "error" | "unread" | "working" | "waiting" | "draft" | "done";
export type ListRow = ThreadView | Launch | NewDraft;

export const isLaunch = (row: ListRow): row is Launch => "draftKey" in row;
export const isDraft = (row: ListRow): row is NewDraft => "choice" in row && !isLaunch(row);
export function rowKey(row: ListRow): string {
  if (isLaunch(row)) return row.id;
  return isDraft(row) ? `draft:${row.choice.key}` : launchOrigin(row) ?? threadKey(row);
}

export const rowStates: RowState[] = ["attention", "working", "error", "waiting", "unread", "draft", "done"];

type SidebarView = {
  grouping: Grouping;
  ordering: Ordering;
  hidden: RowState[];
};

type Seen = { since: number; threads: Record<string, number> };

const seenKey = "sidebar.seen";
export const hiddenNavigationEntries = devicePreference<string[]>("hidden-navigation-entries", [], strings);

export const SIDEBAR_MIN_WIDTH = 240;
export const SIDEBAR_MAX_WIDTH = 480;

const defaultView: SidebarView = { grouping: "workspace", ordering: "updated", hidden: [] };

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
  };
}

function expandedFrom(data: unknown): string[] {
  return Array.isArray(data) ? data.filter((entry): entry is string => typeof entry === "string") : [];
}

const viewState = persisted("sidebar.view", defaultView, json(viewFrom, defaultView));
const seenState = signal<Seen>({ since: Date.now(), threads: {} });
const collapsedState = persisted("sidebar.collapsed", false, flag);
const expandedState = persisted<string[]>("sidebar.expanded", [], json(expandedFrom, []));
const doneOpenState = persisted("sidebar.doneOpen", false, flag);
export const collapsedFolders = signal<Set<string>>(new Set());
const leavingRows = signal<ReadonlySet<string>>(new Set());
const widthState = persisted<number | null>("sidebar.width", null, widthCodec);
let seenLoaded = false;

export const sidebarView = () => viewState();
export const sidebarCollapsed = () => collapsedState();
export const sidebarWidth = () => widthState() ?? (isCompact() ? SIDEBAR_MIN_WIDTH : 260);

export const setSidebarWidth = (width: number) => widthState.set(clampWidth(width));
export const setSidebarCollapsed = (collapsed: boolean) => collapsedState.set(collapsed);
export const doneOpen = () => doneOpenState();
export const toggleDoneOpen = () => doneOpenState.set(!doneOpenState());

const sidebarThreadKey = (thread: ThreadView) => thread.envId === LOCAL ? thread.threadId : threadKey(thread);

export type WorkstreamPlace = "workspace" | "section";

const placeCodec: Codec<WorkstreamPlace> = {
  parse: (raw) => (raw === "workspace" || raw === "section" ? raw : undefined),
  format: (place) => place,
};

export const workstreamPlace = persisted<WorkstreamPlace>("sidebar.projects-in", "workspace", placeCodec);

export const isFolded = (thread: ThreadView) => expandedState().includes(sidebarThreadKey(thread)) === !!thread.workstream;

export function toggleFolded(thread: ThreadView) {
  const key = sidebarThreadKey(thread);
  expandedState.update((current) => (current.includes(key) ? current.filter((id) => id !== key) : [...current, key]));
}

const writeSeen = latestWrite((error) => logProblem("Could not save read markers", error));

function saveSeen() {
  if (!seenLoaded) return;
  void writeSeen(() => writeStored(seenKey, JSON.stringify(seenState())));
}

export function setSidebarView(change: Partial<SidebarView>) {
  viewState.update((current) => ({ ...current, ...change }));
}

export function resetFilters() {
  viewState.set(defaultView);
}

export function filtersActive(): boolean {
  return viewState().hidden.length > 0;
}

export function toggleHidden(state: RowState) {
  const hidden = viewState().hidden;
  setSidebarView({ hidden: hidden.includes(state) ? hidden.filter((entry) => entry !== state) : [...hidden, state] });
}

export const PROJECT_PREVIEW_COUNT = 7;
export const PROJECT_PAGE_COUNT = 7;
export const EXPAND_ALL_WITHIN = 10;

export type PreviewStep = "preview" | "more" | "all";

export type ThreadPreview = { shown: ThreadView[]; hidden: number; step: PreviewStep; next: PreviewStep | null };

export function previewThreads(roots: ThreadView[], requested: PreviewStep, getCurrent: () => ThreadView | undefined, launching = 0): ThreadPreview {
  const room = Math.max(0, PROJECT_PREVIEW_COUNT - launching);
  const current = getCurrent();
  const root = current && threadKey(parentOf(current) ?? current);
  const kept = root ? roots.findIndex((thread) => threadKey(thread) === root) : -1;
  const hiddenPast = (limit: number) => Math.max(0, roots.length - limit - (kept >= limit ? 1 : 0));
  const folded = hiddenPast(room);
  if (folded === 0) return { shown: roots, hidden: 0, step: "preview", next: null };
  const step = requested === "more" && folded <= EXPAND_ALL_WITHIN ? "all" : requested;
  const limits: Record<PreviewStep, number> = { preview: room, more: room + PROJECT_PAGE_COUNT, all: roots.length };
  const hidden = hiddenPast(limits[step]);
  if (hidden === 0) return { shown: roots, hidden: 0, step, next: "preview" };
  const shown = roots.slice(0, limits[step]);
  const keptRoot = roots[kept];
  if (keptRoot && kept >= limits[step]) shown.push(keptRoot);
  return { shown, hidden, step, next: step === "preview" && folded > EXPAND_ALL_WITHIN ? "more" : "all" };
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
  const saved = await loadStored(seenKey).catch((error: unknown) => {
    logProblem("Could not read sidebar history", error);
    return undefined;
  });
  if (saved === undefined) return;
  const restored = parseSeen(saved);
  seenState.update((current) => ({ since: restored.since, threads: { ...restored.threads, ...current.threads } }));
  seenLoaded = true;
  saveSeen();
}

type Refusal = { reason: () => string; untilSeen: boolean };

const refusals = signal<Readonly<Record<string, Refusal>>>({});

function refuse(thread: ThreadRef, refusal: Refusal) {
  refusals.update((current) => ({ ...current, [threadKey(thread)]: refusal }));
}

export function markUndelivered(thread: ThreadRef, reason: () => string) {
  refuse(thread, { reason, untilSeen: true });
}

export const refusalOf = (thread: ThreadRef) => refusals()[threadKey(thread)]?.reason();

function clearRefusal(thread: ThreadRef, seen: boolean) {
  const key = threadKey(thread);
  const current = refusals()[key];
  if (current && (seen || !current.untilSeen)) refusals.update(({ [key]: _, ...rest }) => rest);
}

export function threadFailure(thread: ThreadRef): FailureSlot {
  return {
    text: () => refusalOf(thread),
    show: (reason) => refuse(thread, { reason, untilSeen: false }),
    clear: () => clearRefusal(thread, false),
    live: () => true,
  };
}

const removing = signal<ReadonlySet<string>>(new Set());

export const isBeingRemoved = (thread: ThreadRef) => removing().has(threadKey(thread));

export async function whileRemoving<T>(thread: ThreadRef, run: () => Promise<T>): Promise<T> {
  const key = threadKey(thread);
  removing.update((all) => toggled(all, key, true));
  try {
    return await run();
  } finally {
    removing.update((all) => toggled(all, key, false));
  }
}

export function markSeen(thread: ThreadView) {
  clearRefusal(thread, true);
  const seen = seenState();
  const key = sidebarThreadKey(thread);
  const at = Math.max(thread.updatedAt, thread.newsAt);
  if (seen.threads[key] === at) return;
  seenState.set({ since: seen.since, threads: { ...seen.threads, [key]: at } });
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
  return thread.newsAt > mark;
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

const startedAt = (thread: ThreadView) => thread.runStartedAt ?? thread.latestUserMessageAt ?? thread.createdAt;
const asksUser = (thread: ThreadView) => statusState[thread.status] === "attention" || thread.waitingOnUser
  || thread.pendingRequest === "question" || (thread.workstream?.asking.length ?? 0) > 0;
const runsAgent = (thread: ThreadView) => statusState[thread.status] === "working" || thread.backgroundRunning;

type WorkBelow = { asking: ReadonlySet<string>; runningSince: ReadonlyMap<string, number> };

export function workBelow(all: ThreadView[]): WorkBelow {
  const byKey = indexThreads(all);
  const climb = (from: ThreadView, mark: (key: string) => boolean) => {
    let child: ThreadView | undefined = from;
    while (child && child.creationSource !== "sideChat") {
      const parent = parentOf(child);
      if (!parent || !mark(threadKey(parent))) return;
      child = byKey.get(threadKey(parent));
    }
  };
  const asking = new Set<string>();
  const runningSince = new Map<string, number>();
  const active = all.filter((thread) => !thread.archived);
  for (const thread of active) {
    if (asksUser(thread)) climb(thread, (key) => !asking.has(key) && !!asking.add(key));
  }
  for (const thread of active.filter(runsAgent).sort((a, b) => startedAt(a) - startedAt(b))) {
    climb(thread, (key) => !runningSince.has(key) && !!runningSince.set(key, startedAt(thread)));
  }
  return { asking, runningSince };
}

const below = computed(() => workBelow(allThreads()));

export function rowState(thread: ThreadView): RowState {
  const key = threadKey(thread);
  if (approvalsFor(thread.threadId, thread.envId).length > 0 || asksUser(thread) || below().asking.has(key)) return "attention";
  if (runsAgent(thread) || below().runningSince.has(key)) return "working";
  if (isDone(thread)) return "done";
  if (statusState[thread.status] === "error") return "error";
  if (thread.backgroundWaiting || thread.awaitingSlot) return "waiting";
  if (isUnread(thread)) return "unread";
  if (draftOf(thread).trim().length > 0) return "draft";
  return "done";
}

const yieldsToPause: Record<RowState, boolean> = {
  attention: false,
  working: false,
  error: false,
  waiting: true,
  unread: true,
  draft: true,
  done: true,
};

export const showsPause = (thread: ThreadView, state: RowState) => thread.workstream?.paused === true && !isDone(thread) && yieldsToPause[state];

const sortTime: Record<Ordering | "pinned", (thread: ThreadView) => number> = {
  updated: (thread) => thread.latestUserMessageAt ?? thread.createdAt,
  created: (thread) => thread.createdAt,
  pinned: (thread) => thread.pinnedAt ?? 0,
};

export const sidebarNow = signal(Date.now());

export function trackNow() {
  const clock = pending();
  const tick = () => sidebarNow.set(Date.now());
  watch(lifecycle, (phase) => {
    if (phase === "background") return;
    tick();
    clock.every(15_000, tick);
    return clock.cancel;
  });
}

export const rowAge = (time: number) => formatAge(time, sidebarNow(), "narrow");
export function threadAge(thread: ThreadView, style: "narrow" | "long" | "ago" = "narrow"): string {
  const own = startedAt(thread);
  const since = below().runningSince.get(threadKey(thread));
  return formatAge(since === undefined || (runsAgent(thread) && own < since) ? own : since, sidebarNow(), style);
}

function threadOrder(ordering: Ordering | "pinned") {
  const time = sortTime[ordering];
  return (a: ThreadView, b: ThreadView) => {
    const delta = time(b) - time(a);
    if (delta !== 0) return delta;
    const left = threadKey(a);
    const right = threadKey(b);
    if (left === right) return 0;
    return left < right ? 1 : -1;
  };
}

export function sortThreads(list: ThreadView[], ordering: Ordering | "pinned" = viewState().ordering): ThreadView[] {
  return [...list].sort(threadOrder(ordering));
}

export function sortRoots(list: ThreadView[]): { projects: ThreadView[]; chats: ThreadView[] } {
  const groups = groupBy(sortThreads(list), (thread) => !!thread.workstream);
  return { projects: groups.get(true) ?? [], chats: groups.get(false) ?? [] };
}

export function childrenByParent(all: ThreadView[]): Map<string, ThreadView[]> {
  const groups = new Map<string, ThreadView[]>();
  for (const thread of all) {
    const owner = parentOf(thread);
    if (!owner || thread.creationSource === "sideChat") continue;
    const parent = threadKey(owner);
    const children = groups.get(parent);
    if (children) children.push(thread);
    else groups.set(parent, [thread]);
  }
  const compare = threadOrder(viewState().ordering);
  for (const children of groups.values()) children.sort(compare);
  return groups;
}

export function rowsShown(roots: ThreadView[], families: () => Map<string, ThreadView[]>): number {
  const open = roots.filter((root) => !isFolded(root));
  const unfolded = open.length > 0 ? families() : undefined;
  return open.reduce((count, root) => count + (unfolded?.get(threadKey(root))?.length ?? 0), roots.length);
}

export function keepOrderWhileRenaming(rows: () => ThreadView[], family?: () => ThreadView[]) {
  return computed<ThreadView[]>((previous: ThreadView[] | undefined) => {
    const next = rows();
    const id = renamingId("row");
    if (!id || !previous || !(family?.() ?? next).some((thread) => threadKey(thread) === id)) return next;
    const remaining = indexThreads(next);
    const ordered: ThreadView[] = [];
    for (const thread of previous) {
      const key = threadKey(thread);
      const current = remaining.get(key);
      if (current && remaining.delete(key)) ordered.push(current);
    }
    return ordered.concat([...remaining.values()]);
  });
}

export const isLeaving = (thread: ThreadRef) => leavingRows().has(threadKey(thread));

export function letLeave(thread: ThreadView) {
  if (thread.pinned || !moving()) return;
  const key = threadKey(thread);
  leavingRows.update((current) => new Set(current).add(key));
  later(ROW_LEAVE_MS, () => leavingRows.update((current) => new Set([...current].filter((entry) => entry !== key))));
}

export function passesFilter(thread: ThreadView): boolean {
  if (movedCopy(thread)) return false;
  if (isDone(thread)) return isLeaving(thread);
  const hidden = viewState().hidden;
  return hidden.length === 0 || !hidden.includes(rowState(thread));
}

export const archivedAt = (thread: ThreadView) => thread.archivedAt ?? thread.updatedAt;

const newest = (at: (thread: ThreadView) => number) => (a: ThreadView, b: ThreadView) =>
  at(b) - at(a) || threadKey(a).localeCompare(threadKey(b));

function splitArchived(finished: ThreadView[]) {
  return {
    done: finished.filter((thread) => !thread.archived).sort(newest((thread) => thread.updatedAt)),
    archived: finished.filter((thread) => thread.archived).sort(newest(archivedAt)),
  };
}

export function doneThreads(all: ThreadView[]) {
  const byKey = indexThreads(all);
  const listedParent = (thread: ThreadView) => {
    const parent = parentOf(thread);
    return parent && byKey.get(threadKey(parent));
  };
  const under = new Map<ThreadView, boolean>();
  const underDone = (thread: ThreadView): boolean => {
    const known = under.get(thread);
    if (known !== undefined) return known;
    under.set(thread, false);
    const parent = listedParent(thread);
    const result = !!parent && (isDone(parent) || underDone(parent));
    under.set(thread, result);
    return result;
  };
  const inOpenProject = (thread: ThreadView): boolean => {
    const passed = new Set<ThreadView>();
    for (let at = thread; at.parentThreadId && at.creationSource !== "sideChat" && !passed.has(at);) {
      passed.add(at);
      const parent = listedParent(at);
      if (!parent) return false;
      if (parent.workstream) return !movedCopy(parent);
      at = parent;
    }
    return false;
  };
  const heads = all.filter((thread) => isDone(thread) && !movedCopy(thread) && thread.creationSource !== "sideChat" && !underDone(thread));
  const own = groupBy(heads, inOpenProject);
  const { done: roots, archived } = splitArchived(own.get(false) ?? []);
  return { roots, archived, inProjects: own.get(true) ?? [], kin: all.filter(underDone) };
}

export const doneListing = computed(() => doneThreads(allThreads()));
export const finishedChats = computed(() => {
  const { roots, archived, inProjects } = doneListing();
  return splitArchived([...roots, ...archived, ...inProjects]);
});

const shown = (thread: ThreadView) => !thread.pinned && passesFilter(thread) && !isUnclaimed(thread);
const delegatedElsewhere = (thread: ThreadView) => !!thread.remoteParent && !!parentOf(thread);

export const listed = (threads: ThreadView[]) => threads.filter((thread) => shown(thread) && !delegatedElsewhere(thread));
export const remoteChildren = computed(() => allThreads().filter((thread) => delegatedElsewhere(thread) && shown(thread)));
