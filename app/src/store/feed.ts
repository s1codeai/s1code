import { batch, computed, signal, untracked } from "nsh";
import { Client } from "s1-native";
import { shareInFlight, task, watch as follow } from "../lib/reactive";
import { threadKey, threadOf } from "./session";
import { timelineItems } from "./timeline";
import type { ActionResult, FailureCode, ItemView, ThreadRef, TimelineUpdate } from "./types";

export type ThreadFeed = ReturnType<typeof threadFeed>;

const historyPage = shareInFlight(
  (thread: ThreadRef) => threadKey(thread),
  (thread) => Client.loadOlder(thread.envId, thread.threadId),
);

const automaticPages = 4;

function historyFor(thread: ThreadRef, ids: () => string[]) {
  const failed = signal(false);
  const available = computed(() => ids().length > 0 && Client.hasOlder(thread.envId, thread.threadId));
  let remaining = automaticPages;
  const load = task(async (automatic: boolean) => {
    if (!available() || (automatic && (!remaining || failed()))) return;
    failed.set(false);
    const result = await historyPage(thread).catch((): ActionResult => ({ ok: false }));
    if (!result.ok) failed.set(true);
    else remaining = automatic ? remaining - 1 : 0;
  });
  const canPrefetch = () => available() && !load.busy() && !failed() && remaining > 0;
  return { available, failed, load, canPrefetch };
}

function threadFeed() {
  const selection = signal<ThreadRef | null>(null);
  let opened: ThreadRef | null = null;
  const items = timelineItems(id => opened && Client.item(opened.envId, opened.threadId, id));
  const loadError = signal<FailureCode | null>(null);
  const read = signal(false);
  const queued = signal<ItemView[]>([]);
  const history = computed(() => {
    const selected = selection();
    return selected && historyFor(selected, items.ids);
  });

  function sync(update: TimelineUpdate) {
    batch(() => {
      if (update.queued) queued.set(update.queued);
      if (update.items) loadError.set(null);
      read.set(update.read);
      items.apply(update);
    });
  }

  follow(selection, (selected) => {
    if (!selected) return;
    const { envId, threadId } = selected;
    const current = () => untracked(selection) === selected;
    const stops = [
      Client.onThreadLoadError(envId, threadId, (code) => { if (current()) loadError.set(code); }),
      Client.onThreadItems(envId, threadId, (update) => { if (current()) sync(update); }),
    ];
    return () => {
      for (const stop of stops) stop();
    };
  });

  function watch(envId: string, threadId: string): boolean {
    const current = untracked(selection);
    if (current && current.envId === envId && current.threadId === threadId) return false;
    batch(() => {
      opened = { envId, threadId };
      selection.set(opened);
      loadError.set(null);
      sync(Client.threadItems(envId, threadId));
    });
    return true;
  }

  function close() {
    batch(() => {
      opened = null;
      selection.set(null);
      loadError.set(null);
      read.set(false);
      items.clear();
      queued.set([]);
    });
  }

  function retry() {
    const selected = untracked(selection);
    if (!selected) return;
    loadError.set(null);
    Client.retryThread(selected.envId, selected.threadId);
  }

  return {
    selection: () => selection(),
    threadId: () => selection()?.threadId ?? null,
    envId: () => selection()?.envId ?? null,
    thread: computed(() => {
      const selected = selection();
      return selected ? threadOf(selected.threadId, selected.envId) : undefined;
    }),
    itemIds: () => items.ids(),
    loadError: () => loadError(),
    loading: () => selection() !== null && !read() && loadError() === null && items.ids().length === 0,
    retry,
    turns: () => items.turns(),
    queued: () => queued(),
    item: items.item,
    layout: items.layout,
    itemIdsOfKind: items.itemIdsOfKind,
    rowItems: items.rowItems,
    watch,
    close,
    history,
  };
}

export const mainFeed = threadFeed();
export const sideFeed = threadFeed();
