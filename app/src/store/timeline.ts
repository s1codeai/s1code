import { batch, computed, signal, untracked, type Signal } from "nsh";
import { rememberRecent } from "../lib/collections";
import type { ItemKind, ItemLayout, ItemSnapshot, TimelineUpdate, TurnView } from "./types";

export function changesLayout(previous: ItemLayout, next: ItemLayout): boolean {
  if (previous.kind !== next.kind || previous.turnId !== next.turnId || previous.status !== next.status) return true;
  if (previous.omitsSteps !== next.omitsSteps) return true;
  switch (next.kind) {
    case "agentMsg":
      return previous.phase !== next.phase || previous.substantial !== next.substantial;
    case "thought":
    case "plan":
    case "proposedPlan":
    case "question":
    case "handoffRequest":
    case "linkRequest":
    case "secretRequest":
    case "htmlRender":
    case "sentMessage":
    case "ask":
    case "projectFile":
    case "taskNews":
      return false;
    case "execCommand":
      return previous.exitCode !== next.exitCode;
    case "readSearch":
      return previous.action !== next.action || previous.target !== next.target || previous.viewedImage !== next.viewedImage;
    case "editDiff":
      return previous.path !== next.path || previous.newPath !== next.newPath;
    case "userMsg":
      return previous.clientMsgId !== next.clientMsgId || previous.createdAt !== next.createdAt || previous.wake !== next.wake ||
        previous.answersAsk !== next.answersAsk ||
        previous.movedFrom?.envId !== next.movedFrom?.envId || previous.movedFrom?.threadId !== next.movedFrom?.threadId ||
        previous.movedFrom?.label !== next.movedFrom?.label ||
        previous.text !== next.text || previous.attachments.length !== next.attachments.length;
    case "system":
      return previous.systemCode !== next.systemCode || previous.createdAt !== next.createdAt;
    case "contextReset":
      return previous.resetReason !== next.resetReason || previous.createdAt !== next.createdAt;
    case "delegation":
      return previous.taskStatus !== next.taskStatus || previous.childEnvironmentId !== next.childEnvironmentId || previous.childThreadId !== next.childThreadId;
    case "generic":
      return previous.action !== next.action || previous.target !== next.target || previous.tool !== next.tool || previous.server !== next.server || previous.webSearch !== next.webSearch ||
        previous.childThreadId !== next.childThreadId ||
        previous.viewedImage !== next.viewedImage || previous.images.length !== next.images.length;
  }
}

type IndexedKind = Extract<ItemKind, "question" | "secretRequest" | "ask" | "plan" | "editDiff" | "projectFile" | "htmlRender">;

export function itemIndex(lookup: (id: string) => ItemLayout | undefined) {
  const lists = {
    question: signal<string[]>([]),
    secretRequest: signal<string[]>([]),
    ask: signal<string[]>([]),
    editDiff: signal<string[]>([]),
    plan: signal<string[]>([]),
    projectFile: signal<string[]>([]),
    htmlRender: signal<string[]>([]),
  };
  const indexed = (kind?: ItemKind): kind is IndexedKind => kind !== undefined && Object.hasOwn(lists, kind);
  const group = (ids: string[]) => {
    const groups: Record<IndexedKind, string[]> = { question: [], secretRequest: [], ask: [], editDiff: [], plan: [], projectFile: [], htmlRender: [] };
    for (const id of ids) {
      const kind = lookup(id)?.kind;
      if (indexed(kind)) groups[kind].push(id);
    }
    return groups;
  };
  const kinds = Object.keys(lists) as IndexedKind[];
  const reset = (ids: string[]) => {
    const groups = group(ids);
    for (const kind of kinds) lists[kind].set(groups[kind]);
  };
  return {
    reset,
    update(ids: string[], added: string[], at: number) {
      if (at !== 0 && at + added.length !== ids.length) return reset(ids);
      const groups = group(added);
      for (const kind of kinds) {
        const extra = groups[kind];
        if (extra.length) lists[kind].update(previous => at === 0 ? extra.concat(previous) : previous.concat(extra));
      }
    },
    changed(previous: ItemKind, next: ItemKind) {
      return previous !== next && (indexed(previous) || indexed(next));
    },
    ids: (kind: IndexedKind) => lists[kind](),
  };
}

type Entry = { layout: ItemLayout; version?: Signal<number> };

export function timelineItems(read: (id: string) => ItemSnapshot | null | undefined) {
  const items = new Map<string, Entry>();
  const details = new Map<string, ItemSnapshot>();
  const ids = signal<string[]>([]);
  const turns = signal<TurnView[]>([]);
  const revision = signal(0);
  const lookup = (id: string) => items.get(id)?.layout;
  const index = itemIndex(lookup);
  let appendedTo: string[] | undefined;
  const layoutItem = computed(() => {
    revision();
    return (id: string) => lookup(id);
  });

  function layout(id: string) {
    const entry = items.get(id);
    if (!entry) {
      ids();
      return undefined;
    }
    entry.version ??= signal(0);
    entry.version();
    return entry.layout;
  }

  function item(id: string) {
    if (!layout(id)) return undefined;
    const cached = details.get(id);
    if (cached) return cached.item;
    const snapshot = read(id);
    if (snapshot) rememberRecent(details, id, snapshot, 256);
    return snapshot?.item;
  }

  function reset(rows: ItemLayout[]) {
    for (const entry of items.values()) entry.version?.update(value => value + 1);
    details.clear();
    items.clear();
    appendedTo = undefined;
    for (const layout of rows) items.set(layout.itemId, { layout });
    const next = rows.map(row => row.itemId);
    ids.set(next);
    index.reset(next);
  }

  function splice(rows: ItemLayout[], at: number, replaceTail: boolean) {
    const previous = untracked(ids);
    const added = rows.map(row => row.itemId);
    if (replaceTail && at < previous.length) {
      for (const id of previous.slice(at)) {
        items.get(id)?.version?.update(value => value + 1);
        items.delete(id);
        details.delete(id);
      }
    }
    for (const layout of rows) items.set(layout.itemId, { layout });
    appendedTo = at === previous.length ? previous : undefined;
    if (at === previous.length) ids.set(previous.concat(added));
    else if (replaceTail) ids.set(previous.slice(0, at).concat(added));
    else if (at === 0) ids.set(added.concat(previous));
    else ids.set(previous.slice(0, at).concat(added, previous.slice(at)));
    if (replaceTail && at < previous.length) index.reset(untracked(ids));
    else index.update(untracked(ids), added, at);
  }

  function apply(update: TimelineUpdate) {
    batch(() => {
      if (update.turns) {
        const start = update.turnsFrom;
        turns.set(start == null ? update.turns : untracked(turns).slice(0, start).concat(update.turns));
      }
      if (update.items) {
        if (update.insertAt == null) reset(update.items);
        else splice(update.items, update.insertAt, update.replaceTail);
      }
      let reindex = false;
      for (const next of update.updated) {
        const entry = items.get(next.itemId);
        if (!entry) continue;
        details.delete(next.itemId);
        entry.version?.update(value => value + 1);
        if (!changesLayout(entry.layout, next)) continue;
        reindex ||= index.changed(entry.layout.kind, next.kind);
        entry.layout = next;
        revision.update(value => value + 1);
      }
      if (reindex) index.reset(untracked(ids));
      for (const { itemId, text } of update.appends) {
        const version = items.get(itemId)?.version;
        if (!version) continue;
        const cached = details.get(itemId);
        if (cached) {
          if (cached.seq >= update.seq) continue;
          const item = cached.item;
          details.set(itemId, { seq: update.seq, item: { ...item, text: item.text + text } });
        }
        version.update(value => value + 1);
      }
    });
  }

  return {
    ids, layout, item, apply, turns,
    clear: () => batch(() => { turns.set([]); reset([]); }),
    itemIdsOfKind: index.ids,
    rowItems: () => ({ ids: ids(), appendedTo, item: layoutItem() }),
  };
}
