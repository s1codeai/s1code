import { resource, signal } from "nsh";
import { latest } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { currentThread } from "../../store/selection";
import { isHostPath, threadKey } from "../../store/session";
import { workspaceFileRead } from "../../store/threads";
import type { FileTextView, SearchHitView, ThreadView, WorkspaceEntryView } from "../../store/types";
import { workspaceEntries, workspaceSearch } from "../../store/workbench";
import type { DirState } from "./fileTree";
import { fileRecord, type SelectionRecord } from "./selection";
import { trackSelection } from "./selectionState";

export const dirs = signal<Map<string, DirState>>(new Map());
const expanded = signal<Map<string, Set<string>>>(new Map());
export const treeSearchOpen = signal(false);
let loadedFor: string | null = null;

export type Search = {
  query: () => string;
  hits: () => SearchHitView[] | null;
  searching: () => boolean;
  run: (thread: ThreadView, text: string) => void;
};

function createSearch(): Search {
  const query = signal("");
  const hits = signal<SearchHitView[] | null>(null);
  const searching = signal(false);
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
      return;
    }
    searching.set(true);
    debounce.after(120, () => {
      workspaceSearch(thread, needle, 200)
        .then((view) => {
          if (!fresh()) return;
          searching.set(false);
          hits.set(view.error ? [] : view.entries);
        })
        .catch(() => {
          if (fresh()) searching.set(false);
        });
    });
  };
  return { query: () => query(), hits: () => hits(), searching: () => searching(), run };
}

export const treeSearch = createSearch();
export const homeSearch = createSearch();

export function openSet(thread: ThreadView): Set<string> {
  return expanded().get(threadKey(thread)) ?? new Set();
}

function loadDir(thread: ThreadView, dir: string) {
  dirs.update((current) => new Map(current).set(dir, { entries: current.get(dir)?.entries ?? null, loading: true, error: null, truncated: false }));
  workspaceEntries(thread, dir)
    .then((view) => {
      if (loadedFor !== threadKey(thread)) return;
      dirs.update((current) =>
        new Map(current).set(dir, {
          entries: view.error ? null : view.entries,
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
      dirs.update((current) => new Map(current).set(dir, { entries: null, loading: false, error: "internal", truncated: false }));
    });
}

function singleChain(entries: WorkspaceEntryView[]): string | null {
  const [only, ...rest] = entries.filter((entry) => !entry.ignored);
  return only?.kind === "dir" && rest.length === 0 ? only.path : null;
}

export function refreshFiles(force = false) {
  const thread = currentThread();
  if (!thread) return;
  const key = threadKey(thread);
  if (!force && loadedFor === key) return;
  loadedFor = key;
  dirs.set(new Map());
  loadDir(thread, "");
  for (const dir of openSet(thread)) loadDir(thread, dir);
}

export function toggleDir(thread: ThreadView, path: string, open?: boolean) {
  const key = threadKey(thread);
  const current = new Set(openSet(thread));
  const next = open ?? !current.has(path);
  if (next === current.has(path) && (!next || dirs().get(path)?.entries)) return;
  if (next) current.add(path);
  else current.delete(path);
  expanded.update((map) => new Map(map).set(key, current));
  if (next && !dirs().get(path)?.entries && !dirs().get(path)?.loading) loadDir(thread, path);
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

export const fileWrap = signal(false);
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
  const request = () => {
    const thread = currentThread();
    const target = path();
    return thread && target !== null ? { thread, target } : null;
  };
  const file = resource(request, ({ thread, target }) => {
    range.set(null);
    return workspaceFileRead(thread, target);
  });
  const view = () => file() ?? null;
  const selection = () => {
    const selected = range();
    const value = view();
    const target = path();
    return selected && value && target && !(isMarkdown(target) && markdownRendered())
      ? fileRecord(target, value.text, selected.start, selected.end)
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
