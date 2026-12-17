import { batch, computed, signal, untracked, type Signal } from "nsh";
import { Client } from "s1-native";
import { shareInFlight, task, watch as follow } from "../lib/reactive";
import { threadKey, threadOf } from "./session";
import type { ActionResult, FailureCode, ItemUpdate, ItemView, ThreadRef, TurnView } from "./types";

export type ThreadFeed = ReturnType<typeof threadFeed>;

type ItemEntry = {
  item: ItemView | undefined;
  observed?: Signal<ItemView | undefined>;
  stop: () => void;
};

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
  const revision = signal(0);
  const itemIds = signal<string[]>([]);
  const loadError = signal<FailureCode | null>(null);
  const turns = signal<TurnView[]>([]);
  const queued = signal<ItemView[]>([]);
  const items = new Map<string, ItemEntry>();
  const history = computed(() => {
    const selected = selection();
    return selected && historyFor(selected, itemIds);
  });

  const bump = () => revision.update((value) => value + 1);

  function apply(entry: ItemEntry, update: ItemUpdate) {
    const next = update.kind === "append"
      ? entry.item && { ...entry.item, text: entry.item.text + update.text }
      : update.item;
    if (!next) return;
    batch(() => {
      entry.item = next;
      entry.observed?.set(next);
      if (update.kind === "full") bump();
    });
  }

  function sync(envId: string, threadId: string, ids: string[]) {
    const keep = new Set(ids);
    for (const [id, entry] of items) {
      if (keep.has(id)) continue;
      entry.stop();
      items.delete(id);
    }
    batch(() => {
      for (const id of ids) {
        if (items.has(id)) continue;
        const entry: ItemEntry = {
          item: Client.item(envId, threadId, id) ?? undefined,
          stop: Client.onItem(envId, threadId, id, (update) => {
            if (items.get(id) === entry) apply(entry, update);
          }),
        };
        items.set(id, entry);
      }
      loadError.set(null);
      itemIds.set(ids);
      bump();
    });
  }

  function release() {
    for (const entry of items.values()) entry.stop();
    items.clear();
  }

  follow(selection, (selected) => {
    if (!selected) return;
    const { envId, threadId } = selected;
    const current = () => untracked(selection) === selected;
    sync(envId, threadId, Client.threadItems(envId, threadId));
    turns.set(Client.turns(envId, threadId));
    queued.set(Client.queuedMessages(envId, threadId));
    const stops = [
      Client.onThreadLoadError(envId, threadId, (code) => { if (current()) loadError.set(code); }),
      Client.onThreadItems(envId, threadId, (ids) => { if (current()) sync(envId, threadId, ids); }),
      Client.onTurns(envId, threadId, (next) => { if (current()) turns.set(next); }),
      Client.onQueuedMessages(envId, threadId, (next) => { if (current()) queued.set(next); }),
    ];
    return () => {
      for (const stop of stops) stop();
      release();
    };
  });

  function watch(envId: string, threadId: string): boolean {
    const current = untracked(selection);
    if (current && current.envId === envId && current.threadId === threadId) return false;
    selection.set({ envId, threadId });
    return true;
  }

  function close() {
    batch(() => {
      selection.set(null);
      loadError.set(null);
      itemIds.set([]);
      turns.set([]);
      queued.set([]);
    });
  }

  function item(id: string) {
    const entry = items.get(id);
    if (!entry) return undefined;
    entry.observed ??= signal(entry.item);
    return entry.observed();
  }

  return {
    selection: () => selection(),
    threadId: () => selection()?.threadId ?? null,
    envId: () => selection()?.envId ?? null,
    thread: computed(() => {
      const selected = selection();
      return selected ? threadOf(selected.threadId, selected.envId) : undefined;
    }),
    itemIds: () => itemIds(),
    loadError: () => loadError(),
    turns: () => turns(),
    queued: () => queued(),
    item,
    itemForRowLayout(id: string) {
      revision();
      return items.get(id)?.item;
    },
    watch,
    close,
    history,
  };
}

export const mainFeed = threadFeed();
export const sideFeed = threadFeed();
