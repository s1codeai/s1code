import type { ItemKind, ItemView, TurnView } from "../../store/types";

export function isProviderFailure(item: ItemView): boolean {
  return item.kind === "system" &&
    (item.systemCode === "agentError" || item.systemCode === "agentExited" || item.systemCode === "agentAuthRequired" ||
      item.systemCode === "agentDisabled" || item.systemCode === "agentNotFound" || item.systemCode === "agentNotInstalled");
}

export type Gap = 0 | 4 | 8 | 12 | 16 | 24 | 32;

export type FileChange = { path: string; added: number; removed: number; itemIds: string[] };

export type TurnFooter = { itemId: string; endedAt: number };

export type Row =
  | { kind: "worktreeSetup"; key: string; gap: Gap }
  | { kind: "bubble"; key: string; gap: Gap; itemId: string }
  | { kind: "worked"; key: string; gap: Gap; turnId: string; durationMs: number; arriving: boolean; open: boolean; itemIds: string[] }
  | { kind: "step"; key: string; gap: Gap; itemId: string; nested: boolean }
  | { kind: "delegation"; key: string; gap: Gap; itemId: string }
  | { kind: "delegates"; key: string; gap: Gap; itemIds: string[]; open: boolean }
  | { kind: "explored"; key: string; gap: Gap; itemIds: string[]; open: boolean }
  | { kind: "text"; key: string; gap: Gap; itemId: string; footer?: TurnFooter }
  | { kind: "plan"; key: string; gap: Gap; itemId: string }
  | { kind: "thinking"; key: string; gap: Gap }
  | { kind: "files"; key: string; gap: Gap; turnId: string; files: FileChange[]; footer?: TurnFooter }
  | { kind: "rule"; key: string; gap: Gap; itemId: string };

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
};

function isDelegation(item: ItemView | undefined): boolean {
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

const turnKey = (turnId: string) => `turn:${turnId}`;
export const itemKey = (itemId: string) => `item:${itemId}`;
const exploreKey = (firstId: string) => `explore:${firstId}`;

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

function checkpointChanges(files: NonNullable<TurnView["checkpointFiles"]>): FileChange[] {
  return files.map((file) => ({ path: file.path, added: file.additions, removed: file.deletions, itemIds: [] }));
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

function endsWithFooter(row: Row): boolean {
  return (row.kind === "text" || row.kind === "files") && row.footer !== undefined;
}

function rowGap(previous: Row | undefined, kind: Row["kind"], newTurn: boolean): Gap {
  if (!previous) return 0;
  if (kind === "rule") return 24;
  if (previous.kind === "rule") return 16;
  if (newTurn) return endsWithFooter(previous) ? 4 : 32;
  if (previous.kind === "bubble") return kind === "bubble" ? 8 : 24;
  if (kind === "files") return 12;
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
  mode: "live" | "history" | "delegations",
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
      : mode === "live" && compactTool(current) && compactTool(items[index + 1]);
    if (grouped) {
      let end = index + 1;
      while (delegate ? shown(items[end + 1]) : compactTool(items[end + 1])) end++;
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
    index += 1;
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
      processRows(builder, process, input.isToggled, open ? "history" : "delegations", active);
    } else {
      processRows(builder, process, input.isToggled, "live");
      const running = turn !== undefined && !ended;
      const busy = rest.some((i) => i.kind !== "plan" && isLive(i));
      if (running && !busy) builder.add({ kind: "thinking", key: `thinking:${group.turnId}` });
    }
    for (const plan of plans) builder.add({ kind: "plan", key: `plan:${plan.itemId}`, itemId: plan.itemId });
    const files = turn?.checkpointFiles ? checkpointChanges(turn.checkpointFiles) : fileChanges(rest);
    const listed = ended && files.length > 0;
    const footer = final && turn?.endedAt ? { footer: { itemId: final.itemId, endedAt: turn.endedAt } } : {};
    if (final) builder.add({ kind: "text", key: `text:${final.itemId}`, itemId: final.itemId, ...(listed ? {} : footer) });
    if (outcome) builder.add({ kind: "step", key: `step:${outcome.itemId}`, itemId: outcome.itemId, nested: false });
    if (listed) builder.add({ kind: "files", key: `files:${group.turnId}`, turnId: group.turnId, files, ...footer });
  }
  return builder.rows;
}
