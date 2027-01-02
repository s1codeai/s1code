import type { ItemKind, ItemLayout, MoveOriginView, TurnView } from "../../store/types";
import { compactPaths, relativePath } from "./paths";
import { shownElsewhere } from "./s1tools";
import { isCompactCommand } from "../workbench/compact";

export function isProviderFailure(item: ItemLayout): boolean {
  return item.kind === "system" &&
    (item.systemCode === "agentError" || item.systemCode === "agentExited" || item.systemCode === "agentAuthRequired" ||
      item.systemCode === "agentDisabled" || item.systemCode === "agentNotFound" || item.systemCode === "agentNotInstalled" ||
      item.systemCode === "cloudAgentNotStarted");
}

export type Gap = 0 | 2 | 4 | 6 | 8 | 12 | 14 | 16 | 24 | 26 | 32;

export type TurnFooter = { itemId: string; endedAt: number };

export type PartRow =
  | { kind: "worktreeSetup"; key: string; gap: Gap }
  | { kind: "arrival"; key: string; gap: Gap; itemId: string; from: MoveOriginView }
  | { kind: "bubble"; key: string; gap: Gap; itemId: string; setup?: true }
  | { kind: "queued"; key: string; gap: Gap; itemId: string }
  | { kind: "step"; key: string; gap: Gap; itemId: string; nested: boolean; tail?: true; names?: ReadonlyMap<string, string> }
  | { kind: "delegation"; key: string; gap: Gap; itemId: string }
  | { kind: "delegates"; key: string; gap: Gap; itemIds: string[]; open: boolean }
  | { kind: "explored"; key: string; groupKey: string; gap: Gap; itemIds: string[]; open: boolean; tail?: true }
  | { kind: "text"; key: string; gap: Gap; itemId: string; footer?: TurnFooter }
  | { kind: "plan"; key: string; gap: Gap; itemId: string }
  | { kind: "handoff"; key: string; gap: Gap; itemId: string }
  | { kind: "link"; key: string; gap: Gap; itemId: string }
  | { kind: "render"; key: string; gap: Gap; itemId: string }
  | { kind: "file"; key: string; gap: Gap; itemId: string }
  | { kind: "compacting"; key: string; gap: Gap }
  | { kind: "rule"; key: string; gap: Gap; itemId: string };

export type Row = PartRow
  | { kind: "worked"; key: string; gap: Gap; turnId: string; durationMs: number; stopped: boolean; open: boolean; itemIds: string[] }
  | { kind: "renderGap"; key: string; gap: Gap }
  | { kind: "media"; key: string; gap: Gap; itemId: string; itemIds: string[] }
  | { kind: "working"; key: string; gap: Gap; startedAt: number }
  | { kind: "thinking"; key: string; gap: Gap };

export type Speaker = "user" | "agent";

export function speaker(row: Row): Speaker | undefined {
  if (row.kind === "bubble") return "user";
  return row.kind === "text" ? "agent" : undefined;
}

export type Gapless<T> = T extends unknown ? Omit<T, "gap"> : never;
export type RowSink = { readonly root: string | undefined; add(row: Gapless<PartRow>): void };

export function queuedRows(queued: ItemLayout[], follows: boolean): PartRow[] {
  return queued.map((item, index) => {
    const gap = index === 0 && follows ? 24 : 8;
    if (item.movedFrom) return { kind: "arrival", key: `arrival:${item.itemId}`, itemId: item.itemId, from: item.movedFrom, gap };
    return { kind: "queued", key: `queued:${item.itemId}`, gap, itemId: item.itemId };
  });
}

export type RowInput = {
  ids: string[];
  appendedTo?: string[];
  item: (id: string) => ItemLayout | undefined;
  turns: TurnView[];
  root?: string;
  setup?: boolean;
  isToggled: (key: string) => boolean;
  delegationActive?: (item: ItemLayout) => boolean;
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
  handoffRequest: false,
  linkRequest: false,
  htmlRender: false,
  sentMessage: false,
  ask: true,
  projectFile: false,
  taskNews: false,
};

export function isDelegation(item: ItemLayout | undefined): boolean {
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
  handoffRequest: false,
  linkRequest: false,
  htmlRender: false,
  sentMessage: false,
  ask: false,
  projectFile: false,
  taskNews: false,
};

export function compaction(item: ItemLayout | undefined): boolean {
  return item?.kind === "generic" && item.tool === "context_compaction";
}

export function goalSaved(item: ItemLayout | undefined): boolean {
  return item?.kind === "generic" && item.tool === "project_goal_saved";
}

export function landmark(item: ItemLayout): boolean {
  return (item.kind === "userMsg" && !item.wake) || item.kind === "contextReset" ||
    (item.kind === "system" && item.systemCode === "restartContinuation");
}

export function staysOpen(item: ItemLayout): boolean {
  return item.kind === "proposedPlan" || item.kind === "htmlRender" || item.kind === "linkRequest" || item.kind === "handoffRequest" ||
    item.kind === "sentMessage" || item.kind === "projectFile";
}

function aside(item: ItemLayout): boolean {
  return item.kind === "plan" || staysOpen(item) || compaction(item);
}

export function asksToCompact(item: ItemLayout | undefined): boolean {
  return isCompactCommand(item?.text ?? "") && !item?.attachments?.length;
}

export function runsCompactCommand({ ids, item, turns }: Pick<RowInput, "ids" | "item" | "turns">): boolean {
  const turn = turns.at(-1);
  if (!turn || turn.endedAt != null) return false;
  const asked = ids.findLast(id => {
    const value = item(id);
    return value?.turnId === turn.turnId && value.kind === "userMsg" && !value.wake;
  });
  return asked !== undefined && asksToCompact(item(asked));
}

export function hasImage(item: ItemLayout | undefined): boolean {
  return !!item?.viewedImage || !!item?.images?.length;
}

export function traceItem(item: ItemLayout | undefined): boolean {
  return !!item && !isDelegation(item) && !compaction(item) && isTrace[item.kind];
}

export function failedItem(item: ItemLayout): boolean {
  return item.status === "failed" || (item.kind === "execCommand" && item.exitCode != null && item.exitCode !== 0) ||
    (item.kind === "delegation" && item.taskStatus === "failed");
}

export function isLive(item: ItemLayout): boolean {
  return item.status === "running" || item.status === "pending";
}

export const turnKey = (turnId: string) => `turn:${turnId}`;
export const itemKey = (itemId: string) => `item:${itemId}`;
export const bubbleKey = (item: ItemLayout) => `bubble:${item.clientMsgId ?? item.itemId}`;
const exploreKey = (firstId: string) => `explore:${firstId}`;
const renderKey = (itemId: string) => `render:${itemId}`;

type Group = { start: number; turnId: string; items: ItemLayout[] };

function groupByTurn(input: RowInput, turns: Map<string, TurnView>, prefix?: Group[]): Group[] {
  const groups = prefix?.slice(0, -1) ?? [];
  let pendingReset: Group | undefined;
  for (let start = prefix?.at(-1)?.start ?? 0; start < input.ids.length; start++) {
    const id = input.ids[start];
    const value = id === undefined ? undefined : input.item(id);
    if (!value) continue;
    if (value.kind === "contextReset" && value.resetReason === "userRequested" && !turns.has(value.turnId)) {
      pendingReset = { start, turnId: value.turnId, items: [value] };
      continue;
    }
    if (pendingReset) {
      groups.push(pendingReset);
      pendingReset = undefined;
    }
    const last = groups.at(-1);
    if (last && last.turnId === value.turnId) last.items.push(value);
    else groups.push({ start, turnId: value.turnId, items: [value] });
  }
  return groups;
}

function endsWithFooter(row: Row): boolean {
  return row.kind === "text" && row.footer !== undefined;
}

export function rowGap(previous: Row | undefined, row: Gapless<Row>, newTurn: boolean): Gap {
  const { kind } = row;
  if (!previous || kind === "renderGap") return 0;
  if (previous.kind === "bubble") return newTurn ? 8 : 0;
  if (kind === "rule" || kind === "arrival") return 24;
  if (previous.kind === "rule" || previous.kind === "arrival") return 16;
  if (newTurn) return endsWithFooter(previous) ? 4 : 32;
  if (kind === "bubble") return 16;
  if (previous.kind === "renderGap") return 24;
  const activity = kind === "step" || kind === "explored" || kind === "thinking" || kind === "compacting";
  if (row.kind === "text" && row.footer) return 16;
  if (kind === "plan" || kind === "link" || kind === "handoff" || kind === "render" || previous.kind === "render") return 16;
  if (previous.kind === "working" || previous.kind === "worked") return activity ? 4 : 8;
  if (kind === "text") return previous.kind === "step" || previous.kind === "explored" || previous.kind === "text" ? 8 : 16;
  if (previous.kind === "plan") return 12;
  if (previous.kind === "text") return activity ? 6 : 12;
  const followsAgent = previous.kind === "delegation" || previous.kind === "delegates";
  if (kind === "delegation" && followsAgent) return 0;
  if (kind === "delegation" || kind === "delegates" || followsAgent) return 8;
  return 2;
}

class Builder implements RowSink {
  rows: Row[] = [];
  private firstInTurn = 0;
  readonly root: string | undefined;

  constructor(root?: string) {
    this.root = root;
  }

  startTurn() {
    this.firstInTurn = this.rows.length;
  }

  add(row: Gapless<Row>) {
    this.rows.push({ ...row, gap: rowGap(this.rows.at(-1), row, this.rows.length === this.firstInTurn) });
  }
}

function addDelegation(builder: RowSink, value: ItemLayout) {
  builder.add({ kind: "delegation", key: `delegate:${value.itemId}`, itemId: value.itemId });
}

export function addLandmark(builder: RowSink, item: ItemLayout) {
  const { itemId } = item;
  if (item.movedFrom) builder.add({ kind: "arrival", key: `arrival:${itemId}`, itemId, from: item.movedFrom });
  else if (item.kind === "userMsg") builder.add({ kind: "bubble", key: bubbleKey(item), itemId });
  else if (item.kind === "contextReset") builder.add({ kind: "rule", key: `rule:${itemId}`, itemId });
  else builder.add({ kind: "step", key: `step:${itemId}`, itemId, nested: false });
}

export function addCompaction(builder: RowSink, item: ItemLayout, key?: string) {
  const { itemId } = item;
  if (item.status === "completed") builder.add({ kind: "rule", key: key ?? `rule:${itemId}`, itemId });
  else builder.add({ kind: "step", key: key ?? itemKey(itemId), itemId, nested: false });
}

export function traceNames(items: ItemLayout[], root?: string) {
  const paths = items.flatMap(item => {
    if (item.kind === "readSearch" && item.action === "read") return [item.target];
    if (item.kind !== "editDiff") return [];
    return item.newPath ? [item.path, item.newPath] : [item.path];
  });
  return compactPaths(paths.filter(Boolean).map(path => relativePath(path, root)));
}

function addSteps(builder: RowSink, items: ItemLayout[], nested: boolean) {
  const names = traceNames(items, builder.root);
  for (const entry of items) {
    builder.add({ kind: "step", key: itemKey(entry.itemId), itemId: entry.itemId, nested, names });
  }
}

export function processRows(
  builder: RowSink,
  items: ItemLayout[],
  isToggled: (key: string) => boolean,
  mode: "grouped" | "flat" | "delegations",
  keep: (item: ItemLayout) => boolean = () => true,
) {
  if (mode === "flat") {
    addSteps(builder, items, false);
    return;
  }
  const shown = (item: ItemLayout | undefined) => !!item && isDelegation(item) && (mode !== "delegations" || keep(item));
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
    else if (landmark(current)) addLandmark(builder, current);
    else if (compaction(current)) addCompaction(builder, current);
    else if (traceItem(current)) addSteps(builder, [current], false);
    else if (isStep[current.kind] || current.wake) {
      builder.add({ kind: "step", key: itemKey(current.itemId), itemId: current.itemId, nested: false });
    } else if (current.kind === "agentMsg" || current.kind === "sentMessage") builder.add({ kind: "text", key: `text:${current.itemId}`, itemId: current.itemId });
    else if (current.kind === "proposedPlan") builder.add({ kind: "plan", key: `plan:${current.itemId}`, itemId: current.itemId });
    else if (current.kind === "handoffRequest") builder.add({ kind: "handoff", key: `handoff:${current.itemId}`, itemId: current.itemId });
    else if (current.kind === "linkRequest") builder.add({ kind: "link", key: `link:${current.itemId}`, itemId: current.itemId });
    else if (current.kind === "htmlRender") builder.add({ kind: "render", key: renderKey(current.itemId), itemId: current.itemId });
    else if (current.kind === "projectFile") builder.add({ kind: "file", key: `file:${current.itemId}`, itemId: current.itemId });
    index += 1;
  }
}

export function canKeepLive(item: ItemLayout | undefined): boolean {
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

function showsProgress(rows: Row[], key: string, item: RowInput["item"], active: (entry: ItemLayout) => boolean): boolean {
  const last = rows.at(-1);
  const latest = latestLiveStep(rows, item);
  const row = last?.kind === "step" && last.nested ? rows.findLast(entry => entry.kind === "explored") : latest ?? last;
  if (!row) return false;
  switch (row.kind) {
    case "text":
      return item(row.itemId)?.status === "running";
    case "step": {
      const value = item(row.itemId);
      if (!value) return false;
      if (!traceItem(value) && !compaction(value)) return value.kind !== "plan" && isLive(value);
      if (!isLive(value) && !canKeepLive(value)) return false;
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
    case "arrival":
    case "bubble":
    case "queued":
    case "worked":
    case "plan":
    case "handoff":
    case "link":
    case "render":
    case "file":
    case "renderGap":
    case "media":
    case "working":
    case "thinking":
    case "compacting":
    case "rule":
      return false;
  }
}

function foldedRows(builder: Builder, items: ItemLayout[], input: RowInput, active: (item: ItemLayout) => boolean) {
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

function stretches(items: ItemLayout[]): ItemLayout[][] {
  const parts: ItemLayout[][] = [[]];
  for (const item of items) {
    if (landmark(item)) parts.push([]);
    else parts.at(-1)?.push(item);
  }
  return parts;
}

function settled(builder: Builder, input: RowInput, turn: TurnView, ended: number, items: ItemLayout[], active: (item: ItemLayout) => boolean) {
  const key = turnKey(turn.turnId);
  const stopped = turn.stopReason === "cancelled";
  const lastWords = stopped ? items.findLast(i => i.kind === "agentMsg") : undefined;
  const shown = new Set(items.filter(landmark));
  const outcomes = new Set<ItemLayout>();
  let answer: ItemLayout | undefined;
  let outcome: ItemLayout | undefined;
  const parts = stretches(items);
  for (const part of parts) {
    const last = part.findLast(i => !aside(i));
    answer = part.findLast(i => i.kind === "agentMsg" && (i === last || i === lastWords));
    outcome = part.findLast(isProviderFailure) ?? (last?.kind === "system" ? last : undefined);
    if (answer) shown.add(answer);
    if (outcome) outcomes.add(outcome);
    for (const [index, item] of part.entries()) {
      if (staysOpen(item) || outcomes.has(item)) shown.add(item);
      if (item.kind === "htmlRender") {
        const before = part[index - 1], after = part[index + 1];
        if (before?.kind === "agentMsg") shown.add(before);
        if (after?.kind === "agentMsg") shown.add(after);
      } else if (hasImage(item)) {
        const before = part.findLast((entry, at) => at < index && entry.kind === "agentMsg");
        if (before) shown.add(before);
      }
    }
  }
  const work = items.filter(i => !shown.has(i));
  const fold = stopped || work.some(i => !active(i));
  const open = fold && input.isToggled(key);
  if (fold) builder.add({
    kind: "worked", key, turnId: turn.turnId, itemIds: work.map(i => i.itemId),
    durationMs: Math.max(0, ended - turn.startedAt), stopped, open,
  });
  else if (items.some(i => i.kind === "htmlRender")) builder.add({ kind: "renderGap", key });
  const mode = parts.length === 1 && work.every(traceItem) ? "flat" : "grouped";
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
    if (outcomes.has(item)) builder.add({ kind: "step", key: `step:${item.itemId}`, itemId: item.itemId, nested: false });
    else if (item === answer && !outcome) {
      builder.add({ kind: "text", key: `text:${item.itemId}`, itemId: item.itemId, footer: { itemId: item.itemId, endedAt: ended } });
    } else processRows(builder, [item], input.isToggled, "grouped");
  }
}

function openingLength(items: ItemLayout[]): number {
  const work = items.findIndex(i => !landmark(i));
  return work < 0 ? items.length : work;
}

function addTurn(builder: Builder, group: Group, turn: TurnView | undefined, input: RowInput) {
  const visible = group.items.filter(i => !shownElsewhere(i) && !(i.kind === "system" && i.systemCode === "sideChatContext"));
  const active = (entry: ItemLayout) => isDelegation(entry) && (input.delegationActive ?? isLive)(entry);
  const command = visible.slice(0, openingLength(visible)).find(i => i.kind === "userMsg" && !i.movedFrom);
  const requested = command !== undefined && asksToCompact(command);
  const reported = requested ? visible.find(compaction) : undefined;
  const receipt = reported && !isLive(reported) ? reported : undefined;
  const items = visible.filter(i => i !== reported);
  const compacting = requested && !receipt && turn && turn.endedAt == null && command === items.at(-1);
  const opening = openingLength(items);
  for (const item of items.slice(0, opening)) {
    if (item === command && receipt) addCompaction(builder, receipt, bubbleKey(item));
    else if (item === command && compacting) builder.add({ kind: "compacting", key: bubbleKey(item) });
    else addLandmark(builder, item);
  }
  const rest = items.slice(opening);
  if (!rest.length && (receipt || compacting)) return;
  if (!turn) return processRows(builder, rest, input.isToggled, "grouped");
  if (turn.endedAt != null) {
    if (rest.length || turn.stopReason === "cancelled") settled(builder, input, turn, turn.endedAt, rest, active);
    return;
  }
  builder.add({ kind: "working", key: turnKey(turn.turnId), startedAt: turn.startedAt });
  processRows(builder, rest, input.isToggled, "grouped");
  const activity = `activity:${turn.turnId}`;
  if (!showsProgress(builder.rows, activity, input.item, active)) builder.add({ kind: "thinking", key: activity });
}

type TurnRows = { group: Group; turn?: TurnView; rows: Row[] };

function canReuse(held: TurnRows, group: Group, turn: TurnView | undefined, input: RowInput) {
  if (held.turn?.startedAt !== turn?.startedAt || held.turn?.endedAt !== turn?.endedAt || held.turn?.stopReason !== turn?.stopReason) return false;
  if (held.group !== group && (held.group.items.length !== group.items.length || group.items.some((item, i) => item !== held.group.items[i]))) return false;
  for (const row of held.rows) {
    if (row.kind === "worked" && row.open !== input.isToggled(row.key)) return false;
    if (row.kind === "explored" && row.open !== input.isToggled(row.groupKey)) return false;
  }
  return true;
}

function appendRows(builder: Builder, rows: Row[]) {
  const first = rows[0];
  if (!first) return;
  const gap = rowGap(builder.rows.at(-1), first, true);
  builder.rows.push(first.gap === gap ? first : { ...first, gap });
  for (let i = 1; i < rows.length; i++) {
    const row = rows[i];
    if (row) builder.rows.push(row);
  }
}

type Bubble = Extract<PartRow, { kind: "bubble" }>;
const isBubble = (row: { kind: string }): row is Bubble => row.kind === "bubble";

export function placeSetup<R extends { kind: string }>(rows: (R | PartRow)[]): (R | PartRow)[] {
  const index = rows.findIndex(isBubble);
  const bubble = rows[index];
  if (bubble && isBubble(bubble)) rows[index] = { ...bubble, setup: true };
  else rows.push({ kind: "worktreeSetup", key: "worktree-setup", gap: 0 });
  return rows;
}

export function createGrouping() {
  let previous: { input: RowInput; groups: Group[] } | undefined;
  return (input: RowInput, turns: Map<string, TurnView>): Group[] => {
    const before = previous?.input;
    const append = before && input.appendedTo === before.ids && before.item === input.item && before.turns === input.turns;
    const groups = groupByTurn(input, turns, append ? previous?.groups : undefined);
    previous = { input, groups };
    return groups;
  };
}

export function createRowProjector() {
  const grouping = createGrouping();
  let previous: { root?: string; byFirst: Map<string, TurnRows> } | undefined;
  return (input: RowInput): Row[] => {
    const builder = new Builder(input.root);
    const turns = new Map(input.turns.map(turn => [turn.turnId, turn]));
    const groups = grouping(input, turns);
    const byFirst = new Map<string, TurnRows>();
    for (const group of groups) {
      const key = group.items[0]?.itemId;
      if (key === undefined) continue;
      const turn = turns.get(group.turnId);
      const held = previous?.root === input.root ? previous?.byFirst.get(key) : undefined;
      if (held && canReuse(held, group, turn, input)) {
        appendRows(builder, held.rows);
        byFirst.set(key, held);
        continue;
      }
      const start = builder.rows.length;
      builder.startTurn();
      addTurn(builder, group, turn, input);
      if (!group.items.some(isDelegation)) byFirst.set(key, { group, turn, rows: builder.rows.slice(start) });
    }
    previous = { root: input.root, byFirst };
    return input.setup ? placeSetup(builder.rows) : builder.rows;
  };
}

export function buildRows(input: RowInput): Row[] {
  return createRowProjector()(input);
}
