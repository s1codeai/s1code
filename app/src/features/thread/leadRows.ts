import type { ItemLayout, TurnView } from "../../store/types";
import {
  addCompaction, addLandmark, asksToCompact, bubbleKey, Builder, compaction, groupByTurn, isDelegation, isLive, isProviderFailure,
  landmark, processRows, rowGap, staysOpen, traceItem, turnKey,
  type Gap, type Row, type RowInit, type RowInput, type SentChat,
} from "./rows";
import { s1ToolName, shownElsewhere } from "./s1tools";

const PAUSE_MS = 15 * 60 * 1000;

function leadGap(previous: Row | undefined, row: RowInit, newTurn: boolean): Gap {
  const { kind } = row;
  if (!previous) return 0;
  if (kind === "time") return 24;
  if (kind === "said") return previous.kind === "sent" || previous.kind === "said" ? 8 : 0;
  if (previous.kind === "time") return 16;
  if (kind === "bubble") return 24;
  if (previous.kind === "bubble") return 12;
  if (kind === "sent") return 4;
  if (row.inset || kind === "process") return previous.inset ? 2 : 6;
  if (previous.kind === "said" || previous.kind === "sent" || previous.inset) return 12;
  return rowGap(previous, row, newTurn);
}

type Hung = Map<string, SentChat>;

type Part = { mark?: ItemLayout; shown: ItemLayout[]; work: ItemLayout[]; chats: Map<string, SentChat>; from: Set<string>; answer?: ItemLayout };

const newPart = (mark?: ItemLayout): Part => ({ mark, shown: [], work: [], chats: new Map(), from: new Set() });

function sentChat(item: ItemLayout): SentChat | undefined {
  const sent = isDelegation(item) || (item.kind === "generic" && s1ToolName(item.tool, item.target || undefined) === "s1_thread_send");
  if (!sent || !item.childThreadId) return undefined;
  return { itemId: item.itemId, threadId: item.childThreadId, envId: item.childEnvironmentId ?? undefined, latest: true };
}

const stays = (item: ItemLayout) => item.kind === "agentMsg" || item.kind === "question" || item.kind === "secretRequest" || staysOpen(item) || isProviderFailure(item);

function hear(item: ItemLayout, part: Part, hung: Hung) {
  for (const outcome of item.wokenBy) {
    part.from.add(outcome.threadId);
    const chat = hung.get(outcome.threadId);
    if (chat && outcome.text) chat.outcome = outcome;
  }
}

function hang(chat: SentChat, part: Part, hung: Hung) {
  const before = hung.get(chat.threadId);
  if (before) before.latest = false;
  hung.set(chat.threadId, chat);
  part.chats.set(chat.threadId, chat);
}

function partsOf(items: ItemLayout[], hung: Hung): Part[] {
  let part = newPart();
  const parts = [part];
  for (const item of items) {
    const chat = sentChat(item);
    if (landmark(item)) parts.push(part = newPart(item));
    else if (item.kind === "userMsg") hear(item, part, hung);
    else if (chat) hang(chat, part, hung);
    else if (stays(item)) {
      part.shown.push(item);
      if (item.kind === "agentMsg") part.answer = item;
    } else part.work.push(item);
  }
  return parts;
}

function addShown(builder: Builder, item: ItemLayout, input: RowInput) {
  if (isProviderFailure(item)) builder.add({ kind: "step", key: `step:${item.itemId}`, itemId: item.itemId, nested: false });
  else processRows(builder, [item], input.isToggled, "grouped");
}

function addSent(builder: Builder, part: Part) {
  const chats = [...part.chats.values()];
  const [first] = chats;
  if (first) builder.add({ kind: "sent", key: `sent:${first.itemId}`, chats });
}

function addProcess(builder: Builder, turnId: string, work: ItemLayout[], input: RowInput) {
  builder.inset = true;
  if (!work.some(traceItem)) builder.add({ kind: "process", key: `process:${turnId}`, turnId });
  processRows(builder, work, input.isToggled, work.some(item => item.kind === "agentMsg") ? "grouped" : "flat");
  builder.inset = false;
}

function addSettled(builder: Builder, turn: TurnView | undefined, parts: Part[], input: RowInput) {
  const last = parts.findLast(part => part.answer);
  const open = !!turn && input.isToggled(turnKey(turn.turnId));
  for (const part of parts) {
    if (part.mark) addLandmark(builder, part.mark);
    for (const item of part.shown) {
      if (item.kind === "agentMsg" && item !== part.answer) continue;
      if (item !== part.answer) {
        addShown(builder, item, input);
        continue;
      }
      const ended = part === last && turn?.endedAt != null ? { at: turn.endedAt, open } : undefined;
      builder.add({ kind: "said", key: `said:${item.itemId}`, itemId: item.itemId, from: [...part.from], ended });
      if (!turn || !ended?.open) continue;
      const spoken = parts.flatMap(entry => entry.shown.filter(message => message.kind === "agentMsg" && message !== entry.answer));
      const work = [...parts.flatMap(entry => entry.work), ...spoken].sort((a, b) => a.createdAt - b.createdAt);
      addProcess(builder, turn.turnId, work, input);
    }
    addSent(builder, part);
  }
  if (turn?.endedAt == null || turn.stopReason !== "cancelled") return;
  const durationMs = Math.max(0, turn.endedAt - turn.startedAt);
  builder.add({ kind: "worked", key: `stopped:${turn.turnId}`, turnId: turn.turnId, itemIds: [], durationMs, stopped: true, open: false });
}

function addActivity(builder: Builder, turn: TurnView, part: Part | undefined, input: RowInput) {
  const latest = part?.shown.at(-1);
  if (latest && isLive(latest)) return;
  const key = `activity:${turn.turnId}`;
  const steps = part?.work.filter(traceItem) ?? [];
  if (!steps.some(isLive)) {
    builder.add({ kind: "thinking", key });
    return;
  }
  const open = input.isToggled(key);
  builder.add({ kind: "explored", key, groupKey: key, itemIds: steps.map(item => item.itemId), open, tail: true });
  if (!open) return;
  builder.inset = true;
  processRows(builder, steps, input.isToggled, "flat");
  builder.inset = false;
}

function addRunning(builder: Builder, turn: TurnView, parts: Part[], input: RowInput) {
  for (const part of parts) {
    if (part.mark) addLandmark(builder, part.mark);
    let from = [...part.from];
    for (const item of part.shown) {
      if (item.kind !== "agentMsg") {
        addShown(builder, item, input);
        continue;
      }
      builder.add({ kind: "said", key: `said:${item.itemId}`, itemId: item.itemId, from });
      from = [];
    }
    addSent(builder, part);
  }
  addActivity(builder, turn, parts.at(-1), input);
}

function addCompactTurn(builder: Builder, command: ItemLayout, items: ItemLayout[]) {
  const receipt = items.find(compaction);
  if (receipt && !isLive(receipt)) addCompaction(builder, receipt, bubbleKey(command));
  else builder.add({ kind: "compacting", key: bubbleKey(command) });
}

function addTurn(builder: Builder, items: ItemLayout[], turn: TurnView | undefined, hung: Hung, input: RowInput) {
  const visible = items.filter(item => !shownElsewhere(item) && !(item.kind === "system" && item.systemCode === "sideChatContext"));
  const command = visible.find(item => item.kind === "userMsg" && !item.wake && !item.movedFrom && asksToCompact(item));
  if (command) return addCompactTurn(builder, command, visible);
  const parts = partsOf(visible, hung);
  if (turn && turn.endedAt == null) addRunning(builder, turn, parts, input);
  else addSettled(builder, turn, parts, input);
}

const sameDay = (a: number, b: number) => new Date(a).toDateString() === new Date(b).toDateString();

function same(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (Array.isArray(a) && Array.isArray(b)) return a.length === b.length && a.every((value, index) => same(value, b[index]));
  if (!a || !b || typeof a !== "object" || typeof b !== "object" || a instanceof Map || b instanceof Map) return false;
  const [left, right] = [Object.entries(a), new Map(Object.entries(b))];
  return left.length === right.size && left.every(([key, value]) => right.has(key) && same(value, right.get(key)));
}

export function createLeadProjector() {
  let previous = new Map<string, Row>();
  return (input: RowInput): Row[] => {
    const builder = new Builder(input.root, leadGap);
    const turns = new Map(input.turns.map(turn => [turn.turnId, turn]));
    const hung: Hung = new Map();
    let shownAt: number | undefined;
    for (const group of groupByTurn(input, turns)) {
      const turn = turns.get(group.turnId);
      const at = turn?.startedAt ?? group.items[0]?.createdAt ?? 0;
      const first = builder.rows.length;
      const apart = shownAt === undefined || at - shownAt > PAUSE_MS || !sameDay(at, shownAt);
      if (apart) builder.add({ kind: "time", key: `time:${group.turnId}`, at });
      const start = builder.rows.length;
      builder.startTurn();
      addTurn(builder, group.items, turn, hung, input);
      if (builder.rows.length > start) shownAt = turn?.endedAt ?? at;
      else builder.rows.length = first;
    }
    const rows = builder.rows.map(row => {
      const known = previous.get(row.key);
      return known && same(known, row) ? known : row;
    });
    previous = new Map(rows.map(row => [row.key, row]));
    return rows;
  };
}
