import type { ItemKind, ItemView, TurnView } from "../../store/types";
import { compactPaths, relativePath } from "./paths";
import { shownElsewhere } from "./s1tools";

export function isProviderFailure(item: ItemView): boolean {
  return item.kind === "system" &&
    (item.systemCode === "agentError" || item.systemCode === "agentExited" || item.systemCode === "agentAuthRequired" ||
      item.systemCode === "agentDisabled" || item.systemCode === "agentNotFound" || item.systemCode === "agentNotInstalled");
}

export type Gap = 0 | 2 | 4 | 6 | 8 | 12 | 16 | 24 | 32;

export type TurnFooter = { itemId: string; endedAt: number };

export type Row =
  | { kind: "worktreeSetup"; key: string; gap: Gap }
  | { kind: "bubble"; key: string; gap: Gap; itemId: string }
  | { kind: "queued"; key: string; gap: Gap; itemId: string }
  | { kind: "worked"; key: string; gap: Gap; turnId: string; durationMs: number; open: boolean; itemIds: string[] }
  | { kind: "step"; key: string; gap: Gap; itemId: string; nested: boolean; tail?: true; names?: ReadonlyMap<string, string> }
  | { kind: "delegation"; key: string; gap: Gap; itemId: string }
  | { kind: "delegates"; key: string; gap: Gap; itemIds: string[]; open: boolean }
  | { kind: "explored"; key: string; groupKey: string; gap: Gap; itemIds: string[]; open: boolean; tail?: true }
  | { kind: "text"; key: string; gap: Gap; itemId: string; footer?: TurnFooter }
  | { kind: "plan"; key: string; gap: Gap; itemId: string }
  | { kind: "render"; key: string; gap: Gap; itemId: string }
  | { kind: "working"; key: string; gap: Gap; startedAt: number }
  | { kind: "thinking"; key: string; gap: Gap }
  | { kind: "rule"; key: string; gap: Gap; itemId: string };

type Without<T, K extends PropertyKey> = T extends unknown ? Omit<T, K> : never;
type RowInit = Without<Row, "gap">;

export function queuedRows(queued: ItemView[], follows: boolean): Row[] {
  return queued.map((item, index) => ({
    kind: "queued", key: `queued:${item.itemId}`, gap: index === 0 && follows ? 24 : 8, itemId: item.itemId,
  }));
}

export type RowInput = {
  ids: string[];
  item: (id: string) => ItemView | undefined;
  turns: TurnView[];
  root?: string;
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
  secretRequest: true,
  htmlRender: false,
  sentMessage: false,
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
  secretRequest: false,
  htmlRender: false,
  sentMessage: false,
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
const renderKey = (itemId: string) => `render:${itemId}`;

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

function rowGap(previous: Row | undefined, row: RowInit, newTurn: boolean): Gap {
  const { kind } = row;
  if (!previous) return 0;
  if (kind === "rule") return 24;
  if (previous.kind === "rule") return 16;
  if (newTurn) return endsWithFooter(previous) ? 4 : 32;
  if (previous.kind === "bubble") return kind === "bubble" ? 8 : 24;
  const activity = kind === "step" || kind === "explored" || kind === "thinking";
  if (row.kind === "text" && row.footer) return 16;
  if (kind === "plan" || kind === "render" || previous.kind === "render") return 16;
  if (previous.kind === "working" || previous.kind === "worked") return activity ? 4 : 8;
  if (kind === "text") return previous.kind === "step" || previous.kind === "explored" || previous.kind === "text" ? 8 : 16;
  if (previous.kind === "plan") return 12;
  if (previous.kind === "text") return activity ? 6 : 12;
  const followsAgent = previous.kind === "delegation" || previous.kind === "delegates";
  if (kind === "delegation" && followsAgent) return 0;
  if (kind === "delegation" || kind === "delegates" || followsAgent) return 8;
  return 2;
}

class Builder {
  rows: Row[] = [];
  private firstInTurn = 0;
  readonly root: string | undefined;

  constructor(root?: string) {
    this.root = root;
  }

  startTurn() {
    this.firstInTurn = this.rows.length;
  }

  add(row: RowInit) {
    const gap = rowGap(this.rows.at(-1), row, this.rows.length === this.firstInTurn);
    this.rows.push({ ...row, gap });
  }
}

function addDelegation(builder: Builder, value: ItemView) {
  builder.add({ kind: "delegation", key: `delegate:${value.itemId}`, itemId: value.itemId });
}

export function traceNames(items: ItemView[], root?: string) {
  const paths = items.flatMap(item => {
    if (item.kind === "readSearch" && item.action === "read") return [item.target];
    if (item.kind !== "editDiff") return [];
    return item.newPath ? [item.path, item.newPath] : [item.path];
  });
  return compactPaths(paths.filter(Boolean).map(path => relativePath(path, root)));
}

function addSteps(builder: Builder, items: ItemView[], nested: boolean) {
  const names = traceNames(items, builder.root);
  for (const entry of items) {
    builder.add({ kind: "step", key: itemKey(entry.itemId), itemId: entry.itemId, nested, names });
  }
}

function processRows(
  builder: Builder,
  items: ItemView[],
  isToggled: (key: string) => boolean,
  mode: "grouped" | "flat" | "delegations",
  keep: (item: ItemView) => boolean = () => true,
) {
  if (mode === "flat") {
    addSteps(builder, items, false);
    return;
  }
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
      if (!delegate && run.filter(item => item.kind !== "thought").length === 1) {
        addSteps(builder, run, false);
        index = end + 1;
        continue;
      }
      const key = delegate ? `delegates:${current.itemId}` : exploreKey(current.itemId);
      const open = delegate ? !isToggled(key) : isToggled(key);
      const itemIds = run.map((item) => item.itemId);
      if (delegate) builder.add({ kind: "delegates", key, itemIds, open });
      else builder.add({ kind: "explored", key, groupKey: key, itemIds, open });
      if (open) {
        if (delegate) for (const entry of run) addDelegation(builder, entry);
        else addSteps(builder, run, true);
      }
      index = end + 1;
      continue;
    }
    if (delegate) addDelegation(builder, current);
    else if (traceItem(current)) addSteps(builder, [current], false);
    else if (isStep[current.kind] || current.wake) {
      builder.add({ kind: "step", key: itemKey(current.itemId), itemId: current.itemId, nested: false });
    } else if (current.kind === "agentMsg" || current.kind === "sentMessage") builder.add({ kind: "text", key: `text:${current.itemId}`, itemId: current.itemId });
    else if (current.kind === "proposedPlan") builder.add({ kind: "plan", key: `plan:${current.itemId}`, itemId: current.itemId });
    else if (current.kind === "htmlRender") builder.add({ kind: "render", key: renderKey(current.itemId), itemId: current.itemId });
    else if (current.kind === "contextReset") builder.add({ kind: "rule", key: `rule:${current.itemId}`, itemId: current.itemId });
    index += 1;
  }
}

export function canKeepLive(item: ItemView | undefined): boolean {
  return !!item && item.status === "completed" && !failedItem(item);
}

function latestLiveStep(rows: Row[], item: RowInput["item"]) {
  for (let index = rows.length - 1; index >= 0; index--) {
    const row = rows[index];
    if (row?.kind !== "step") break;
    const value = item(row.itemId);
    if (!value || !traceItem(value)) break;
    if (isLive(value)) return row;
  }
  return undefined;
}

function showsProgress(rows: Row[], key: string, item: RowInput["item"], active: (entry: ItemView) => boolean): boolean {
  const last = rows.at(-1);
  const latest = latestLiveStep(rows, item);
  const row = last?.kind === "step" && last.nested ? rows.findLast(entry => entry.kind === "explored") : latest ?? last;
  if (!row) return false;
  switch (row.kind) {
    case "text":
      return item(row.itemId)?.status === "running";
    case "step": {
      const value = item(row.itemId);
      if (!traceItem(value)) return !!value && value.kind !== "plan" && isLive(value);
      if (!value || (!isLive(value) && !canKeepLive(value))) return false;
      row.key = key;
      row.tail = true;
      return true;
    }
    case "explored": {
      const running = row.open ? !!latest : row.itemIds.some(id => {
        const value = item(id);
        return value && isLive(value);
      });
      if (!running && !canKeepLive(item(row.itemIds.at(-1) ?? ""))) return false;
      row.key = key;
      if (!row.open) row.tail = true;
      else if (latest) latest.tail = true;
      return true;
    }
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
    case "queued":
    case "worked":
    case "plan":
    case "render":
    case "working":
    case "thinking":
    case "rule":
      return false;
  }
}

export function buildRows(input: RowInput): Row[] {
  const builder = new Builder(input.root);
  const turns = new Map(input.turns.map((turn) => [turn.turnId, turn]));
  for (const group of groupByTurn(input, turns)) {
    builder.startTurn();
    const turn = turns.get(group.turnId);
    const rest: ItemView[] = [];
    for (const item of group.items) {
      if (shownElsewhere(item)) continue;
      if (item.kind === "userMsg" && !item.wake) {
        builder.add({ kind: "bubble", key: `bubble:${item.clientMsgId ?? item.itemId}`, itemId: item.itemId });
      } else if (item.kind === "system" && item.systemCode === "restartContinuation") {
        builder.add({ kind: "step", key: `step:${item.itemId}`, itemId: item.itemId, nested: false });
      } else {
        rest.push(item);
      }
    }
    const ended = turn?.endedAt != null;
    const last = rest.findLast((item) => item.kind !== "proposedPlan" && item.kind !== "htmlRender" && item.kind !== "sentMessage");
    const outcome = ended ? rest.findLast(isProviderFailure) ?? (last?.kind === "system" ? last : undefined) : undefined;
    const final = ended && last?.kind === "agentMsg" ? last : undefined;
    const plans = ended ? rest.filter((i) => i.kind === "proposedPlan") : [];
    const renders = ended ? rest.filter((i) => i.kind === "htmlRender") : [];
    const sent = ended ? rest.filter((i) => i.kind === "sentMessage") : [];
    const process = rest.filter((i) => i.itemId !== final?.itemId && i.itemId !== outcome?.itemId && !plans.includes(i) && !renders.includes(i) && !sent.includes(i));
    const active = (entry: ItemView) => isDelegation(entry) && (input.delegationActive ?? isLive)(entry);
    const foldable = process.some((entry) => !active(entry));
    if (ended && turn && foldable) {
      const key = turnKey(turn.turnId);
      const open = input.isToggled(key);
      builder.add({
        kind: "worked",
        key,
        turnId: turn.turnId,
        itemIds: process.map(item => item.itemId),
        durationMs: Math.max(0, (turn.endedAt ?? turn.startedAt) - turn.startedAt),
        open,
      });
      const view = process.every(traceItem) ? "flat" : "grouped";
      processRows(builder, process, input.isToggled, open ? view : "delegations", active);
    } else if (turn && !ended) {
      builder.add({ kind: "working", key: turnKey(turn.turnId), startedAt: turn.startedAt });
      processRows(builder, process, input.isToggled, "grouped");
      const key = `activity:${group.turnId}`;
      if (!showsProgress(builder.rows, key, input.item, active)) builder.add({ kind: "thinking", key });
    } else {
      processRows(builder, process, input.isToggled, "grouped");
    }
    for (const message of sent) builder.add({ kind: "text", key: `text:${message.itemId}`, itemId: message.itemId });
    for (const render of renders) builder.add({ kind: "render", key: renderKey(render.itemId), itemId: render.itemId });
    for (const plan of plans) builder.add({ kind: "plan", key: `plan:${plan.itemId}`, itemId: plan.itemId });
    const footer = final && turn?.endedAt ? { footer: { itemId: final.itemId, endedAt: turn.endedAt } } : {};
    if (final) builder.add({ kind: "text", key: `text:${final.itemId}`, itemId: final.itemId, ...footer });
    if (outcome) builder.add({ kind: "step", key: `step:${outcome.itemId}`, itemId: outcome.itemId, nested: false });
  }
  return builder.rows;
}
