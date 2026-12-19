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
  | { kind: "worked"; key: string; gap: Gap; turnId: string; durationMs: number; stopped: boolean; open: boolean; itemIds: string[] }
  | { kind: "step"; key: string; gap: Gap; itemId: string; nested: boolean; tail?: true; names?: ReadonlyMap<string, string> }
  | { kind: "delegation"; key: string; gap: Gap; itemId: string }
  | { kind: "delegates"; key: string; gap: Gap; itemIds: string[]; open: boolean }
  | { kind: "explored"; key: string; groupKey: string; gap: Gap; itemIds: string[]; open: boolean; tail?: true }
  | { kind: "text"; key: string; gap: Gap; itemId: string; footer?: TurnFooter }
  | { kind: "plan"; key: string; gap: Gap; itemId: string }
  | { kind: "render"; key: string; gap: Gap; itemId: string }
  | { kind: "renderGap"; key: string; gap: Gap }
  | { kind: "media"; key: string; gap: Gap; itemId: string; itemIds: string[] }
  | { kind: "working"; key: string; gap: Gap; startedAt: number }
  | { kind: "thinking" | "compacting"; key: string; gap: Gap }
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

function compaction(item: ItemView | undefined): boolean {
  return item?.kind === "generic" && item.tool === "context_compaction";
}

function hasImage(item: ItemView | undefined): boolean {
  return !!item?.viewedImage || !!item?.images?.length;
}

function traceItem(item: ItemView | undefined): boolean {
  return !!item && !isDelegation(item) && !compaction(item) && isTrace[item.kind];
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
  if (!previous || kind === "renderGap") return 0;
  if (kind === "rule") return 24;
  if (previous.kind === "rule") return 16;
  if (newTurn) return endsWithFooter(previous) ? 4 : 32;
  if (previous.kind === "bubble" || previous.kind === "renderGap") return kind === "bubble" ? 8 : 24;
  const activity = kind === "step" || kind === "explored" || kind === "thinking" || kind === "compacting";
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
    else if (compaction(current) && current.status === "completed") builder.add({ kind: "rule", key: `rule:${current.itemId}`, itemId: current.itemId });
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
    case "renderGap":
    case "media":
    case "working":
    case "thinking":
    case "compacting":
    case "rule":
      return false;
  }
}

function foldedRows(builder: Builder, items: ItemView[], input: RowInput, active: (item: ItemView) => boolean) {
  let from = 0;
  while (from < items.length) {
    const item = items[from];
    if (!item) break;
    let to = from + 1;
    if (hasImage(item)) {
      while (hasImage(items[to])) to++;
      builder.add({ kind: "media", key: `media:${item.itemId}`, itemId: item.itemId, itemIds: items.slice(from, to).map(i => i.itemId) });
    } else if (isDelegation(item)) {
      while (to < items.length && isDelegation(items[to])) to++;
      processRows(builder, items.slice(from, to), input.isToggled, "delegations", active);
    }
    from = to;
  }
}

function settled(
  builder: Builder, input: RowInput, turn: TurnView, key: string, items: ItemView[],
  active: (item: ItemView) => boolean, started: number, ended: number, finalSegment: boolean,
) {
  const last = items.findLast(i => i.kind !== "plan" && i.kind !== "proposedPlan" && i.kind !== "htmlRender" && i.kind !== "sentMessage");
  const outcome = items.findLast(isProviderFailure) ?? (last?.kind === "system" ? last : undefined);
  const answer = items.findLast(i => i.kind === "agentMsg");
  const shown = new Set<ItemView>();
  if (answer && (answer === last || !finalSegment || turn.stopReason === "cancelled")) shown.add(answer);
  if (outcome) shown.add(outcome);
  for (const [index, item] of items.entries()) {
    if (item.kind === "htmlRender" || item.kind === "sentMessage" || item.kind === "proposedPlan" || compaction(item)) shown.add(item);
    if (item.kind === "htmlRender" || hasImage(item)) {
      const before = items[index - 1], after = items[index + 1];
      if (before?.kind === "agentMsg") shown.add(before);
      if (after?.kind === "agentMsg") shown.add(after);
    }
  }
  const work = items.filter(i => !shown.has(i));
  const stopped = finalSegment && turn.stopReason === "cancelled";
  const fold = stopped || work.some(i => !active(i));
  const open = fold && input.isToggled(key);
  if (fold) builder.add({
    kind: "worked", key, turnId: turn.turnId, itemIds: work.map(i => i.itemId),
    durationMs: Math.max(0, ended - started), stopped, open,
  });
  else if (items.some(i => i.kind === "htmlRender")) builder.add({ kind: "renderGap", key });
  const mode = work.every(traceItem) ? "flat" : "grouped";
  let from = 0;
  for (let i = 0; i <= items.length; i++) {
    const item = items[i];
    if (item && !shown.has(item)) continue;
    if (i > from) {
      const run = items.slice(from, i);
      if (open) processRows(builder, run, input.isToggled, mode);
      else foldedRows(builder, run, input, active);
    }
    from = i + 1;
    if (!item) break;
    if (item === outcome) builder.add({ kind: "step", key: `step:${item.itemId}`, itemId: item.itemId, nested: false });
    else if (item === answer && finalSegment && !outcome) {
      builder.add({ kind: "text", key: `text:${item.itemId}`, itemId: item.itemId, footer: { itemId: item.itemId, endedAt: ended } });
    } else processRows(builder, [item], input.isToggled, "grouped");
  }
}

function addTurn(builder: Builder, group: Group, turn: TurnView | undefined, input: RowInput) {
  const items = group.items.filter(i => !shownElsewhere(i) && !(i.kind === "system" && i.systemCode === "sideChatContext"));
  const active = (entry: ItemView) => isDelegation(entry) && (input.delegationActive ?? isLive)(entry);
  const command = items.find(i => i.kind === "userMsg" && !i.wake);
  const receipt = items.some(compaction);
  const compact = command?.text?.trim().toLowerCase() === "/compact" && !command.attachments?.length
    && (receipt || (turn && turn.endedAt == null && command === items.at(-1)));
  const commandKey = command && `bubble:${command.clientMsgId ?? command.itemId}`;
  const firstRow = builder.rows.length;
  let from = 0;
  let key = turnKey(group.turnId);
  let started = turn?.startedAt ?? 0;
  const flush = (until: number, next?: ItemView) => {
    const rest = items.slice(from, until);
    if (!turn) return processRows(builder, rest, input.isToggled, "grouped");
    const end = next?.createdAt ?? turn.endedAt;
    if (end != null) return settled(builder, input, turn, key, rest, active, started, end, !next);
    if (compact && !receipt) builder.add({ kind: "compacting", key: commandKey ?? itemKey(command.itemId) });
    if (!compact) builder.add({ kind: "working", key, startedAt: started });
    processRows(builder, rest, input.isToggled, "grouped");
    const activity = `activity:${group.turnId}`;
    if (!compact && !showsProgress(builder.rows, activity, input.item, active)) builder.add({ kind: "thinking", key: activity });
  };
  for (const [index, item] of items.entries()) {
    const user = item.kind === "userMsg" && !item.wake;
    const restart = item.kind === "system" && item.systemCode === "restartContinuation";
    if (!user && !restart && item.kind !== "contextReset") continue;
    if (index > from) {
      flush(index, item);
      key = `turn:${group.turnId}:${item.itemId}`;
      started = item.createdAt;
    }
    if (user) {
      if (!(compact && command === item)) builder.add({ kind: "bubble", key: `bubble:${item.clientMsgId ?? item.itemId}`, itemId: item.itemId });
    } else if (restart) builder.add({ kind: "step", key: `step:${item.itemId}`, itemId: item.itemId, nested: false });
    else builder.add({ kind: "rule", key: `rule:${item.itemId}`, itemId: item.itemId });
    from = index + 1;
  }
  if (from < items.length || turn && (turn.endedAt == null || turn.stopReason === "cancelled")) flush(items.length);
  if (!compact || !commandKey) return;
  const done = builder.rows.slice(firstRow).find(row => row.kind === "rule" && compaction(input.item(row.itemId)));
  if (done) done.key = commandKey;
}

export function buildRows(input: RowInput): Row[] {
  const builder = new Builder(input.root);
  const turns = new Map(input.turns.map(turn => [turn.turnId, turn]));
  for (const group of groupByTurn(input, turns)) {
    builder.startTurn();
    addTurn(builder, group, turns.get(group.turnId), input);
  }
  return builder.rows;
}
