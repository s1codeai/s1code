import { batch, signal, untracked, type Signal } from "nsh";
import { Client } from "s1-native";
import { task, watch as follow } from "../lib/reactive";
import { threadOf } from "./session";
import type { ActionResult, ItemUpdate, ItemView, ThreadRef, TurnView } from "./types";

export type ThreadFeed = ReturnType<typeof threadFeed>;

type ItemEntry = { value: Signal<ItemView | undefined>; stop: () => void };

function threadFeed() {
  const selection = signal<ThreadRef | null>(null);
  const revision = signal(0);
  const itemIds = signal<string[]>([]);
  const turns = signal<TurnView[]>([]);
  const queued = signal<ItemView[]>([]);
  const items = new Map<string, ItemEntry>();

  const bump = () => revision.update((value) => value + 1);

  function apply(value: Signal<ItemView | undefined>, update: ItemUpdate) {
    if (update.kind === "append") {
      value.update((current) => (current ? { ...current, text: current.text + update.text } : current));
      return;
    }
    const snapshot = update.item;
    if (!snapshot) return;
    batch(() => {
      value.set(snapshot);
      bump();
    });
  }

  function sync(envId: string, ids: string[]) {
    const keep = new Set(ids);
    for (const [id, entry] of items) {
      if (keep.has(id)) continue;
      entry.stop();
      items.delete(id);
    }
    batch(() => {
      for (const id of ids) {
        if (items.has(id)) continue;
        const value = signal<ItemView | undefined>(Client.item(envId, id) ?? undefined);
        items.set(id, { value, stop: Client.onItem(envId, id, (update) => apply(value, update)) });
      }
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
    sync(envId, Client.threadItems(envId, threadId));
    turns.set(Client.turns(envId, threadId));
    queued.set(Client.queuedMessages(envId, threadId));
    const stops = [
      Client.onThreadItems(envId, threadId, (ids) => sync(envId, ids)),
      Client.onTurns(envId, threadId, (next) => turns.set(next)),
      Client.onQueuedMessages(envId, threadId, (next) => queued.set(next)),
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
      itemIds.set([]);
      turns.set([]);
      queued.set([]);
    });
  }

  const item = (id: string) => items.get(id)?.value();

  return {
    selection: () => selection(),
    threadId: () => selection()?.threadId ?? null,
    envId: () => selection()?.envId ?? null,
    thread() {
      const selected = selection();
      return selected ? threadOf(selected.threadId, selected.envId) : undefined;
    },
    itemIds: () => itemIds(),
    turns: () => turns(),
    queued: () => queued(),
    item,
    itemForRowLayout(id: string) {
      revision();
      return untracked(() => item(id));
    },
    watch,
    close,
    loadOlder: task(async (settled: (result: ActionResult) => void) => {
      const selected = selection();
      if (!selected || !Client.hasOlder(selected.envId, selected.threadId)) return;
      settled(await Client.loadOlder(selected.envId, selected.threadId));
    }),
  };
}

export const mainFeed = threadFeed();
export const sideFeed = threadFeed();
