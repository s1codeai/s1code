import { computed, signal } from "nsh";
import { snapshotResource } from "../../lib/snapshot";
import { flag, persisted } from "../../lib/persisted";
import { latest, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { currentThread } from "../../store/selection";
import { isHostPath, isOnline, rootOf, threadKey } from "../../store/session";
import { recentFile, workspaceFileRead } from "../../store/threads";
import type { FileTextView, SearchHitView, ThreadView, WorkspaceEntryView } from "../../store/types";
import { recentDirectory, workspaceEntries, workspaceSearch } from "../../store/workbench";
import type { DirState } from "./fileTree";
import { fileSelection, type SelectionRecord } from "./selection";
import { trackSelection } from "./selectionState";

export const dirs = signal<Map<string, DirState>>(new Map());
const expanded = signal<Map<string, Set<string>>>(new Map());
const collapsed: ReadonlySet<string> = new Set();
let loadedFor: string | null = null;
export const fileCheckout = computed(() => {
  const thread = currentThread();
  return thread ? JSON.stringify([threadKey(thread), rootOf(thread), thread.gitStatus?.branch, thread.worktreeRemoved]) : null;
});
export const filesOnline = computed(() => isOnline(currentThread()?.envId ?? ""));

type Search = {
  query: () => string;
  hits: () => SearchHitView[] | null;
  searching: () => boolean;
  failed: () => boolean;
  run: (thread: ThreadView, text: string) => void;
};

function createSearch(): Search {
  const query = signal("");
  const hits = signal<SearchHitView[] | null>(null);
  const searching = signal(false);
  const failed = signal(false);
  const debounce = pending();
  const request = latest();
  const run = (thread: ThreadView, text: string) => {
    query.set(text);
    debounce.cancel();
    const fresh = request();
    const needle = text.trim();
    if (!needle) {
      hits.set(null);
      searching.set(false);
      failed.set(false);
      return;
    }
    searching.set(true);
    failed.set(false);
    debounce.after(120, () => {
      workspaceSearch(thread, needle, 200).then((view) => (view.error ? null : view.entries), () => null).then((found) => {
        if (!fresh()) return;
        searching.set(false);
        failed.set(found === null);
        if (found) hits.set(found);
      });
    });
  };
  return { query: () => query(), hits: () => hits(), searching: () => searching(), failed: () => failed(), run };
}

export const treeSearch = createSearch();

export function openSet(thread: ThreadView): ReadonlySet<string> {
  return expanded().get(threadKey(thread)) ?? collapsed;
}

export const filesLoading = () => [...dirs().values()].some((dir) => dir.loading);

export function loadDir(thread: ThreadView, dir: string, force = false) {
  const checkout = fileCheckout();
  if (!checkout || !filesOnline()) return;
  const key = JSON.stringify([checkout, dir]);
  const previous = dirs().get(dir);
  const saved = !force || !previous ? recentDirectory(key) : null;
  const value = saved?.value ?? previous;
  const request = { entries: value?.entries ?? null, loading: force || !saved?.fresh, error: null, truncated: value?.truncated ?? false };
  dirs.update((current) => new Map(current).set(dir, request));
  if (!request.loading) return;
  workspaceEntries(thread, dir, key)
    .then((view) => {
      if (dirs().get(dir) !== request) return;
      dirs.update((current) =>
        new Map(current).set(dir, {
          entries: view.error ? request.entries : view.entries,
          loading: false,
          error: view.error ?? null,
          truncated: view.truncated,
        }),
      );
      if (view.error || dir !== "") return;
      const chain = singleChain(view.entries);
      if (chain) toggleDir(thread, chain, true);
    })
    .catch(() => {
      if (dirs().get(dir) !== request) return;
      dirs.update((current) => new Map(current).set(dir, { ...request, loading: false, error: "internal" }));
    });
}

function singleChain(entries: WorkspaceEntryView[]): string | null {
  const [only, ...rest] = entries.filter((entry) => !entry.ignored);
  return only?.kind === "dir" && rest.length === 0 ? only.path : null;
}

export function refreshFiles(force = false) {
  const thread = currentThread();
  const key = fileCheckout();
  if (loadedFor !== key) dirs.set(new Map());
  loadedFor = key;
  if (!thread || !key) return;
  loadDir(thread, "", force);
  for (const dir of openSet(thread)) loadDir(thread, dir, force);
}

export function toggleDir(thread: ThreadView, path: string, open?: boolean) {
  const key = threadKey(thread);
  const prior = openSet(thread);
  const next = open ?? !prior.has(path);
  const directory = dirs().get(path);
  if (next === prior.has(path) && (!next || directory?.entries || directory?.loading)) return;
  const current = new Set(prior);
  if (next) current.add(path);
  else current.delete(path);
  expanded.update((map) => new Map(map).set(key, current));
  if (next && !dirs().get(path)?.loading) loadDir(thread, path);
}

export function revealFile(thread: ThreadView, path: string) {
  if (isHostPath(path)) return;
  const parts = path.split("/");
  for (let index = 1; index < parts.length; index += 1) toggleDir(thread, parts.slice(0, index).join("/"), true);
}

export function collapseAll(thread: ThreadView) {
  expanded.update((map) => new Map(map).set(threadKey(thread), new Set()));
}

export const isMarkdown = (path: string) => /\.(md|markdown|mdx)$/i.test(path);

export const fileWrap = persisted("files-wrap", false, flag);
export const fileLineNumbers = persisted("files-line-numbers", true, flag);
export const markdownRendered = signal(true);

export type FileDoc = {
  view: () => FileTextView | null;
  loading: () => boolean;
  failed: () => boolean;
  retry: () => void;
  selectedRange: () => { start: number; end: number } | null;
  selection: () => SelectionRecord | null;
  select: (start: number, end: number) => void;
  clearSelection: () => void;
};

export function loadFile(path: () => string | null): FileDoc {
  const range = signal<{ start: number; end: number } | null>(null);
  const request = computed(() => {
    const checkout = fileCheckout();
    const target = path();
    return checkout && target !== null ? JSON.stringify([checkout, target]) : null;
  });
  const file = snapshotResource<FileTextView>(request, (key) => {
    const saved = recentFile(key);
    return saved ? { value: saved, fresh: false } : null;
  }, async (key) => {
    const target = path();
    const thread = currentThread();
    if (!thread || target === null) throw new Error("Missing file target");
    const result = await workspaceFileRead(thread, target, isHostPath(target) ? undefined : key);
    if (result.error === "disconnected" || result.error === "remoteTimeout") throw new Error(result.error);
    return result;
  }, { online: filesOnline });
  watch(request, () => range.set(null));
  const contents = computed(() => file()?.text);
  const record = computed(() => fileSelection(contents() ?? ""));
  watch(contents, () => range.set(null));
  const view = () => file() ?? null;
  const selection = () => {
    const selected = range();
    const value = view();
    const target = path();
    return selected && value && target && !(isMarkdown(target) && markdownRendered())
      ? record()(target, selected.start, selected.end)
      : null;
  };
  trackSelection(() => `file:${path() ?? ""}`, selection);
  return {
    view,
    loading: () => file.loading(),
    failed: () => Boolean(file.error() || view()?.error),
    retry: () => file.refetch(),
    selectedRange: () => range(),
    selection,
    select: (start, end) => range.set({ start, end }),
    clearSelection: () => range.set(null),
  };
}
