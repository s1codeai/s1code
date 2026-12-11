import type { ItemKind, ItemView, TurnView } from "../../store/types";

export function isProviderFailure(item: ItemView): boolean {
  return item.kind === "system" &&
    (item.systemCode === "agentError" || item.systemCode === "agentExited" || item.systemCode === "agentAuthRequired" ||
      item.systemCode === "agentDisabled" || item.systemCode === "agentNotFound" || item.systemCode === "agentNotInstalled");
}

export type Gap = 0 | 4 | 8 | 12 | 16 | 24 | 32;

export type TurnFooter = { itemId: string; endedAt: number };

export type Row =
  | { kind: "worktreeSetup"; key: string; gap: Gap }
  | { kind: "bubble"; key: string; gap: Gap; itemId: string }
  | { kind: "worked"; key: string; gap: Gap; turnId: string; durationMs: number; arriving: boolean; open: boolean; itemIds: string[] }
  | { kind: "step"; key: string; gap: Gap; itemId: string; nested: boolean; tail?: true }
  | { kind: "delegation"; key: string; gap: Gap; itemId: string }
  | { kind: "delegates"; key: string; gap: Gap; itemIds: string[]; open: boolean }
  | { kind: "explored"; key: string; gap: Gap; itemIds: string[]; open: boolean; tail?: true }
  | { kind: "text"; key: string; gap: Gap; itemId: string; footer?: TurnFooter }
  | { kind: "plan"; key: string; gap: Gap; itemId: string }
  | { kind: "working"; key: string; gap: Gap; startedAt: number }
  | { kind: "thinking"; key: string; gap: Gap }
  | { kind: "rule"; key: string; gap: Gap; itemId: string }
  | { kind: "stewardBriefing"; key: string; gap: Gap; itemId: string };

type Without<T, K extends PropertyKey> = T extends unknown ? Omit<T, K> : never;
type RowInit = Without<Row, "gap">;

export type RowInput = {
  ids: string[];
  item: (id: string) => ItemView | undefined;
  turns: TurnView[];
  previousActive?: string;
  isToggled: (key: string) => boolean;
  delegationActive?: (item: ItemView) => boolean;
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
  stewardBriefing: false,
};

function isDelegation(item: ItemView | undefined): boolean {
  return item?.kind === "delegation" || (item?.kind === "generic" && item.action === "delegate");
}

const isTrace: Record<ItemKind, boolean> = {
  userMsg: false,
  proposedPlan: false,
  question: false,
  agentMsg: false,
  contextReset: false,
  thought: true,
  plan: false,
  readSearch: true,
  editDiff: true,
  execCommand: true,
  delegation: false,
  generic: true,
  system: false,
  stewardBriefing: false,
};

function traceItem(item: ItemView | undefined): boolean {
  return !!item && !isDelegation(item) && isTrace[item.kind];
}

export function failedItem(item: ItemView): boolean {
  return item.status === "failed" || (item.kind === "execCommand" && item.exitCode != null && item.exitCode !== 0) ||
    (item.kind === "delegation" && item.taskStatus === "failed");
}

export function isLive(item: ItemView): boolean {
  return item.status === "running" || item.status === "pending";
}

const turnKey = (turnId: string) => `turn:${turnId}`;
export const itemKey = (itemId: string) => `item:${itemId}`;
const exploreKey = (firstId: string) => `explore:${firstId}`;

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

function endsWithFooter(row: Row): boolean {
  return row.kind === "text" && row.footer !== undefined;
}

function rowGap(previous: Row | undefined, kind: Row["kind"], newTurn: boolean): Gap {
  if (!previous) return 0;
  if (kind === "rule") return 24;
  if (previous.kind === "rule") return 16;
  if (kind === "stewardBriefing" || previous.kind === "stewardBriefing") return 16;
  if (newTurn) return endsWithFooter(previous) ? 4 : 32;
  if (previous.kind === "bubble") return kind === "bubble" ? 8 : 24;
  if (previous.kind === "working") return kind === "text" || kind === "plan" ? 16 : 8;
  if (kind === "thinking") return previous.kind === "text" || previous.kind === "plan" ? 12 : 8;
  if (previous.kind === "worked") return !previous.open && kind === "text" ? 16 : 8;
  if (kind === "text" || kind === "plan") return 16;
  if (previous.kind === "text" || previous.kind === "plan") return 12;
  const followsAgent = previous.kind === "delegation" || previous.kind === "delegates";
  if (kind === "delegation" && followsAgent) return 0;
  if (kind === "delegation" || kind === "delegates" || followsAgent) return 8;
  return 4;
}

class Builder {
  rows: Row[] = [];
  private firstInTurn = 0;

  startTurn() {
    this.firstInTurn = this.rows.length;
  }

  add(row: RowInit) {
    const gap = rowGap(this.rows.at(-1), row.kind, this.rows.length === this.firstInTurn);
    this.rows.push({ ...row, gap });
  }
}

function addDelegation(builder: Builder, value: ItemView) {
  builder.add({ kind: "delegation", key: `delegate:${value.itemId}`, itemId: value.itemId });
}

function processRows(
  builder: Builder,
  items: ItemView[],
  isToggled: (key: string) => boolean,
  mode: "grouped" | "flat" | "delegations",
  keep: (item: ItemView) => boolean = () => true,
) {
  const shown = (item: ItemView | undefined) => !!item && isDelegation(item) && (mode !== "delegations" || keep(item));
  let index = 0;
  while (index < items.length) {
    const current = items[index];
    if (!current) break;
    const delegate = shown(current);
    if (!delegate && mode === "delegations") {
      index++;
      continue;
    }
    const grouped = delegate
      ? shown(items[index + 1])
      : mode === "grouped" && traceItem(current) && traceItem(items[index + 1]);
    if (grouped) {
      let end = index + 1;
      while (delegate ? shown(items[end + 1]) : traceItem(items[end + 1])) end++;
      const run = items.slice(index, end + 1);
      const key = delegate ? `delegates:${current.itemId}` : exploreKey(current.itemId);
      const open = delegate ? !isToggled(key) : isToggled(key);
      builder.add({ kind: delegate ? "delegates" : "explored", key, itemIds: run.map((item) => item.itemId), open });
      if (open) {
        for (const entry of run) {
          if (delegate) addDelegation(builder, entry);
          else builder.add({ kind: "step", key: itemKey(entry.itemId), itemId: entry.itemId, nested: true });
        }
      }
      index = end + 1;
      continue;
    }
    if (delegate) addDelegation(builder, current);
    else if (isStep[current.kind] || current.wake) {
      builder.add({ kind: "step", key: itemKey(current.itemId), itemId: current.itemId, nested: false });
    } else if (current.kind === "agentMsg") builder.add({ kind: "text", key: `text:${current.itemId}`, itemId: current.itemId });
    else if (current.kind === "proposedPlan") builder.add({ kind: "plan", key: `plan:${current.itemId}`, itemId: current.itemId });
    else if (current.kind === "contextReset") builder.add({ kind: "rule", key: `rule:${current.itemId}`, itemId: current.itemId });
    else if (current.kind === "stewardBriefing") builder.add({ kind: "stewardBriefing", key: `briefing:${current.itemId}`, itemId: current.itemId });
    index += 1;
  }
}

function settled(item: ItemView | undefined): boolean {
  return !item || failedItem(item) || item.status === "cancelled";
}

function showsProgress(row: Row | undefined, item: RowInput["item"], active: (entry: ItemView) => boolean): boolean {
  if (!row) return false;
  switch (row.kind) {
    case "text":
      return item(row.itemId)?.status === "running";
    case "step": {
      const value = item(row.itemId);
      if (!traceItem(value)) return !!value && value.kind !== "plan" && isLive(value);
      if (settled(value)) return false;
      row.tail = true;
      return true;
    }
    case "explored":
      if (settled(item(row.itemIds.at(-1) ?? ""))) return false;
      row.tail = true;
      return true;
    case "delegation": {
      const value = item(row.itemId);
      return !!value && active(value);
    }
    case "delegates":
      return row.itemIds.some((id) => {
        const value = item(id);
        return !!value && active(value);
      });
    case "worktreeSetup":
    case "bubble":
    case "worked":
    case "plan":
    case "working":
    case "thinking":
    case "rule":
    case "stewardBriefing":
      return false;
  }
}

export function buildRows(input: RowInput): Row[] {
  const builder = new Builder();
  const turns = new Map(input.turns.map((turn) => [turn.turnId, turn]));
  for (const group of groupByTurn(input, turns)) {
    builder.startTurn();
    const turn = turns.get(group.turnId);
    const users = group.items.filter((i) => i.kind === "userMsg" && !i.wake);
    const rest = group.items.filter((i) => i.kind !== "userMsg" || i.wake);
    for (const user of users) builder.add({ kind: "bubble", key: `bubble:${user.itemId}`, itemId: user.itemId });
    const ended = turn?.endedAt != null;
    const last = rest.findLast((item) => item.kind !== "proposedPlan");
    const outcome = ended ? rest.findLast(isProviderFailure) ?? (last?.kind === "system" ? last : undefined) : undefined;
    const final = ended && last?.kind === "agentMsg" ? last : undefined;
    const plans = ended ? rest.filter((i) => i.kind === "proposedPlan") : [];
    const process = rest.filter((i) => i.itemId !== final?.itemId && i.itemId !== outcome?.itemId && !plans.includes(i));
    const active = (entry: ItemView) => isDelegation(entry) && (input.delegationActive ?? isLive)(entry);
    const foldable = process.some((entry) => !active(entry));
    if (ended && turn && foldable) {
      const key = turnKey(turn.turnId);
      const open = input.isToggled(key);
      builder.add({
        kind: "worked",
        key,
        turnId: turn.turnId,
        arriving: input.previousActive === turn.turnId,
        itemIds: process.map(item => item.itemId),
        durationMs: Math.max(0, (turn.endedAt ?? turn.startedAt) - turn.startedAt),
        open,
      });
      const view = process.every(traceItem) ? "flat" : "grouped";
      processRows(builder, process, input.isToggled, open ? view : "delegations", active);
    } else if (turn && !ended) {
      builder.add({ kind: "working", key: turnKey(turn.turnId), startedAt: turn.startedAt });
      processRows(builder, process, input.isToggled, "grouped");
      if (!showsProgress(builder.rows.at(-1), input.item, active)) builder.add({ kind: "thinking", key: `thinking:${group.turnId}` });
    } else {
      processRows(builder, process, input.isToggled, "grouped");
    }
    for (const plan of plans) builder.add({ kind: "plan", key: `plan:${plan.itemId}`, itemId: plan.itemId });
    const footer = final && turn?.endedAt ? { footer: { itemId: final.itemId, endedAt: turn.endedAt } } : {};
    if (final) builder.add({ kind: "text", key: `text:${final.itemId}`, itemId: final.itemId, ...footer });
    if (outcome) builder.add({ kind: "step", key: `step:${outcome.itemId}`, itemId: outcome.itemId, nested: false });
  }
  return builder.rows;
}
