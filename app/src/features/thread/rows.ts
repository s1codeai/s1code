import type { ItemKind, ItemView, TurnView } from "../../store/client";

export type Gap = "none" | "step" | "block" | "tight";

export type FileChange = { path: string; added: number; removed: number; itemIds: string[] };

export type Row =
  | { kind: "bubble"; key: string; gap: Gap; itemId: string }
  | { kind: "worked"; key: string; gap: Gap; turnId: string; durationMs: number; failures: number; arriving: boolean; open: boolean }
  | { kind: "step"; key: string; gap: Gap; itemId: string; nested: boolean }
  | { kind: "delegation"; key: string; gap: Gap; itemId: string }
  | { kind: "delegates"; key: string; gap: Gap; itemIds: string[]; open: boolean }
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
  previousActive?: string;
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

export function isDelegation(item: ItemView | undefined): boolean {
  return item?.kind === "delegation" || (item?.kind === "generic" && item.action === "delegate");
}

function compactTool(item: ItemView | undefined): boolean {
  return !!item && !isDelegation(item) && !isLive(item) && (item.kind === "readSearch" || item.kind === "editDiff" ||
    item.kind === "execCommand" || item.kind === "generic");
}

export function failedItem(item: ItemView): boolean {
  return item.status === "failed" || (item.kind === "execCommand" && item.exitCode != null && item.exitCode !== 0) ||
    (item.kind === "delegation" && item.taskStatus === "failed");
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

function groupByTurn(input: RowInput, turns: Map<string, TurnView>): Group[] {
  const groups: Group[] = [];
  let pendingReset: ItemView | undefined;
  for (const id of input.ids) {
    const value = input.item(id);
    if (!value) continue;
    if (value.kind === "contextReset" && value.resetReason === "userRequested" && !turns.has(value.turnId)) {
      pendingReset = value;
      continue;
    }
    if (pendingReset) {
      groups.push({ turnId: pendingReset.turnId, items: [pendingReset] });
      pendingReset = undefined;
    }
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

function addDelegation(builder: Builder, value: ItemView) {
  builder.step({ kind: "delegation", key: `delegate:${value.itemId}`, itemId: value.itemId });
}

function processRows(builder: Builder, items: ItemView[], isOpen: (key: string) => boolean, compact: boolean) {
  let index = 0;
  while (index < items.length) {
    const current = items[index];
    if (!current) break;
    const delegate = isDelegation(current);
    const grouped = delegate
      ? isDelegation(items[index + 1])
      : compact && compactTool(current) && compactTool(items[index + 1]);
    if (grouped) {
      let end = index + 1;
      while (delegate ? isDelegation(items[end + 1]) : compactTool(items[end + 1])) end++;
      const run = items.slice(index, end + 1);
      const key = delegate ? `delegates:${current.itemId}` : exploreKey(current.itemId);
      const open = isOpen(key);
      builder.step({ kind: delegate ? "delegates" : "explored", key, itemIds: run.map((item) => item.itemId), open });
      if (open) {
        for (const entry of run) {
          if (delegate) addDelegation(builder, entry);
          else builder.step({ kind: "step", key: itemKey(entry.itemId), itemId: entry.itemId, nested: true });
        }
      }
      index = end + 1;
      continue;
    }
    if (delegate) addDelegation(builder, current);
    else if (isStep[current.kind] || current.wake) {
      builder.step({ kind: "step", key: itemKey(current.itemId), itemId: current.itemId, nested: false });
    } else if (current.kind === "agentMsg") builder.block({ kind: "text", key: `text:${current.itemId}`, itemId: current.itemId });
    else if (current.kind === "proposedPlan") builder.block({ kind: "plan", key: `plan:${current.itemId}`, itemId: current.itemId });
    else if (current.kind === "contextReset") builder.block({ kind: "rule", key: `rule:${current.itemId}`, itemId: current.itemId });
    index += 1;
  }
}

export function buildRows(input: RowInput): Row[] {
  const builder = new Builder();
  const turns = new Map(input.turns.map((turn) => [turn.turnId, turn]));
  for (const group of groupByTurn(input, turns)) {
    const turn = turns.get(group.turnId);
    const users = group.items.filter((i) => i.kind === "userMsg" && !i.wake);
    const rest = group.items.filter((i) => i.kind !== "userMsg" || i.wake);
    for (const user of users) builder.block({ kind: "bubble", key: `bubble:${user.itemId}`, itemId: user.itemId });
    const ended = turn?.endedAt != null;
    const last = rest.findLast((item) => item.kind !== "proposedPlan");
    const outcome = ended && last?.kind === "system" ? last : undefined;
    const final = ended && last?.kind === "agentMsg" ? last : undefined;
    const plans = ended ? rest.filter((i) => i.kind === "proposedPlan") : [];
    const process = rest.filter((i) => i.itemId !== final?.itemId && i.itemId !== outcome?.itemId && !plans.includes(i));
    const foldable = process.length > 1 || (process.length === 1 && !isDelegation(process[0]));
    if (ended && turn && foldable) {
      const key = turnKey(turn.turnId);
      const open = input.isOpen(key);
      builder.step({
        kind: "worked",
        key,
        turnId: turn.turnId,
        arriving: input.previousActive === turn.turnId,
        failures: process.filter(failedItem).length,
        durationMs: Math.max(0, (turn.endedAt ?? turn.startedAt) - turn.startedAt),
        open,
      });
      if (open) processRows(builder, process, input.isOpen, false);
      else for (const entry of process) {
        if (isDelegation(entry)) addDelegation(builder, entry);
      }
    } else {
      processRows(builder, process, input.isOpen, true);
      const running = turn !== undefined && !ended;
      const busy = rest.some((i) => i.kind !== "plan" && isLive(i));
      if (running && !busy) builder.step({ kind: "thinking", key: `thinking:${group.turnId}` });
    }
    for (const plan of plans) builder.block({ kind: "plan", key: `plan:${plan.itemId}`, itemId: plan.itemId });
    if (final) {
      builder.block({ kind: "text", key: `text:${final.itemId}`, itemId: final.itemId });
      builder.block({ kind: "footer", key: `footer:${group.turnId}`, itemId: final.itemId, endedAt: turn?.endedAt ?? 0 }, true);
    }
    if (outcome) builder.step({ kind: "step", key: `step:${outcome.itemId}`, itemId: outcome.itemId, nested: false });
    const files = fileChanges(rest);
    if (ended && files.length > 0) builder.block({ kind: "files", key: `files:${group.turnId}`, turnId: group.turnId, files });
  }
  return builder.rows;
}
