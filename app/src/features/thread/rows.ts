import type { ItemKind, ItemView, TurnView } from "../../store/client";

export type Gap = "none" | "step" | "block" | "tight";

export type FileChange = { path: string; added: number; removed: number; itemIds: string[] };

export type Row =
  | { kind: "bubble"; key: string; gap: Gap; itemId: string }
  | { kind: "worked"; key: string; gap: Gap; turnId: string; durationMs: number; open: boolean }
  | { kind: "step"; key: string; gap: Gap; itemId: string; nested: boolean }
  | { kind: "explored"; key: string; gap: Gap; itemIds: string[]; open: boolean }
  | { kind: "text"; key: string; gap: Gap; itemId: string }
  | { kind: "plan"; key: string; gap: Gap; itemId: string }
  | { kind: "thinking"; key: string; gap: Gap }
  | { kind: "footer"; key: string; gap: Gap; itemId: string; endedAt: number }
  | { kind: "files"; key: string; gap: Gap; turnId: string; files: FileChange[] }
  | { kind: "rule"; key: string; gap: Gap; itemId: string };

type Without<T, K extends PropertyKey> = T extends unknown ? Omit<T, K> : never;
type RowInit = Without<Row, "gap">;

export type RowInput = {
  ids: string[];
  item: (id: string) => ItemView | undefined;
  turns: TurnView[];
  isOpen: (key: string) => boolean;
};

const isStep: Record<ItemKind, boolean> = {
  userMsg: false,
  proposedPlan: false,
  question: true,
  agentMsg: false,
  contextReset: false,
  thought: true,
  plan: true,
  readSearch: true,
  editDiff: true,
  execCommand: true,
  delegation: true,
  generic: true,
  system: true,
};

export function isExploration(item: ItemView): boolean {
  return item.kind === "readSearch" || (item.kind === "generic" && item.action === "fetch");
}

function traceGroup(item: ItemView | undefined): "exploration" | "commands" | undefined {
  if (!item || item.status === "failed" || item.status === "cancelled") return undefined;
  if (isExploration(item)) return "exploration";
  if (item.kind === "execCommand" && item.status === "completed") return "commands";
  return undefined;
}

export function isLive(item: ItemView): boolean {
  return item.status === "running" || item.status === "pending";
}

export const turnKey = (turnId: string) => `turn:${turnId}`;
export const itemKey = (itemId: string) => `item:${itemId}`;
export const exploreKey = (firstId: string) => `explore:${firstId}`;

export function fileChanges(items: ItemView[]): FileChange[] {
  const byPath = new Map<string, FileChange>();
  for (const item of items) {
    if (item.kind !== "editDiff" || item.status !== "completed") continue;
    const path = item.newPath ?? item.path;
    const entry = byPath.get(path) ?? { path, added: 0, removed: 0, itemIds: [] };
    entry.added += item.added;
    entry.removed += item.removed;
    entry.itemIds.push(item.itemId);
    byPath.set(path, entry);
  }
  return [...byPath.values()];
}

type Group = { turnId: string; items: ItemView[] };

function groupByTurn(ids: string[], item: (id: string) => ItemView | undefined): Group[] {
  const groups: Group[] = [];
  for (const id of ids) {
    const value = item(id);
    if (!value) continue;
    const last = groups.at(-1);
    if (last && last.turnId === value.turnId) last.items.push(value);
    else groups.push({ turnId: value.turnId, items: [value] });
  }
  return groups;
}

class Builder {
  rows: Row[] = [];
  private lastWasStep = false;

  private gap(step: boolean, tight = false): Gap {
    if (this.rows.length === 0) return "none";
    if (tight) return "tight";
    return step && this.lastWasStep ? "step" : "block";
  }

  block(row: RowInit, tight = false) {
    this.rows.push({ ...row, gap: this.gap(false, tight) } as Row);
    this.lastWasStep = false;
  }

  step(row: RowInit) {
    this.rows.push({ ...row, gap: this.gap(true) } as Row);
    this.lastWasStep = true;
  }
}

function processRows(builder: Builder, items: ItemView[], isOpen: (key: string) => boolean) {
  let index = 0;
  while (index < items.length) {
    const current = items[index];
    if (!current) break;
    const group = traceGroup(current);
    if (group) {
      let end = index;
      while (traceGroup(items[end + 1]) === group) end += 1;
      const run = items.slice(index, end + 1);
      if (run.length > 1) {
        const key = exploreKey(current.itemId);
        const open = isOpen(key);
        builder.step({ kind: "explored", key, itemIds: run.map((i) => i.itemId), open });
        if (open) {
          for (const nested of run) builder.step({ kind: "step", key: `nested:${nested.itemId}`, itemId: nested.itemId, nested: true });
        }
      } else {
        builder.step({ kind: "step", key: `step:${current.itemId}`, itemId: current.itemId, nested: false });
      }
      index = end + 1;
      continue;
    }
    if (current.kind === "agentMsg") builder.block({ kind: "text", key: `text:${current.itemId}`, itemId: current.itemId });
    else if (current.kind === "proposedPlan") builder.block({ kind: "plan", key: `plan:${current.itemId}`, itemId: current.itemId });
    else if (current.kind === "userMsg" && current.wake) builder.step({ kind: "step", key: `step:${current.itemId}`, itemId: current.itemId, nested: false });
    else if (current.kind === "contextReset") builder.block({ kind: "rule", key: `rule:${current.itemId}`, itemId: current.itemId });
    else if (isStep[current.kind]) builder.step({ kind: "step", key: `step:${current.itemId}`, itemId: current.itemId, nested: false });
    index += 1;
  }
}

export function buildRows(input: RowInput): Row[] {
  const builder = new Builder();
  const turns = new Map(input.turns.map((turn) => [turn.turnId, turn]));
  for (const group of groupByTurn(input.ids, input.item)) {
    const turn = turns.get(group.turnId);
    const users = group.items.filter((i) => i.kind === "userMsg" && !i.wake);
    const rest = group.items.filter((i) => i.kind !== "userMsg" || i.wake);
    for (const user of users) builder.block({ kind: "bubble", key: `bubble:${user.itemId}`, itemId: user.itemId });
    const ended = turn?.endedAt != null;
    const answers = rest.filter((i) => i.kind === "agentMsg");
    const final = ended ? answers.at(-1) : undefined;
    const plans = ended ? rest.filter((i) => i.kind === "proposedPlan") : [];
    const process = rest.filter((i) => i.itemId !== final?.itemId && !plans.includes(i));
    if (ended && turn && process.length > 0) {
      const key = turnKey(turn.turnId);
      const open = input.isOpen(key);
      builder.step({
        kind: "worked",
        key,
        turnId: turn.turnId,
        durationMs: Math.max(0, (turn.endedAt ?? turn.startedAt) - turn.startedAt),
        open,
      });
      if (open) processRows(builder, process, input.isOpen);
    } else {
      processRows(builder, process, input.isOpen);
      const running = turn !== undefined && !ended;
      const busy = rest.some((i) => i.kind !== "plan" && isLive(i));
      if (running && !busy) builder.step({ kind: "thinking", key: `thinking:${group.turnId}` });
    }
    for (const plan of plans) builder.block({ kind: "plan", key: `plan:${plan.itemId}`, itemId: plan.itemId });
    if (final) {
      builder.block({ kind: "text", key: `text:${final.itemId}`, itemId: final.itemId });
      builder.block({ kind: "footer", key: `footer:${group.turnId}`, itemId: final.itemId, endedAt: turn?.endedAt ?? 0 }, true);
    }
    const files = fileChanges(rest);
    if (ended && files.length > 0) builder.block({ kind: "files", key: `files:${group.turnId}`, turnId: group.turnId, files });
  }
  return builder.rows;
}
