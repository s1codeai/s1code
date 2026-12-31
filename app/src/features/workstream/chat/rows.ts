import type { ChatOutcomeView, ItemLayout, TurnView } from "../../../store/types";
import {
  addCompaction, addLandmark, asksToCompact, bubbleKey, compaction, createGrouping, isDelegation, isLive, isProviderFailure, landmark,
  placeSetup, processRows, staysOpen, turnKey,
  type Gap, type Gapless, type PartRow, type RowInput, type RowSink,
} from "../../thread/rows";
import { s1ToolName, shownElsewhere } from "../../thread/s1tools";
import { doingIn, type Doing } from "./doing";
import { asks, placeMessages, works, type Place } from "./messages";

export type SentChat = { itemId: string; threadId: string; envId?: string; outcome?: ChatOutcomeView; latest: boolean };

export type Steps = { turnId: string; open: boolean };

export type MessageTools = { itemId: string; steps?: Steps };

export type LeadRow = (
  | PartRow
  | { kind: "time"; key: string; gap: Gap; at: number }
  | { kind: "said"; key: string; gap: Gap; itemId: string; from: string[]; steps?: Steps; toolsBelow?: true }
  | { kind: "status"; key: string; gap: Gap; lead: Gap; turnId: string; doing: Doing; hold: boolean; steps?: Steps }
  | { kind: "loading"; key: string; gap: Gap; turnId: string }
  | { kind: "ended"; key: string; gap: Gap; stoppedAfterMs?: number; steps?: Steps }
  | { kind: "sent"; key: string; gap: Gap; chats: SentChat[] }
  | { kind: "ask"; key: string; gap: Gap; itemId: string }
) & { inset?: true; tools?: MessageTools };

const PAUSE_MS = 15 * 60 * 1000;

const sameDay = (a: number, b: number) => new Date(a).toDateString() === new Date(b).toDateString();

const apart = (at: number, before: number) => at - before > PAUSE_MS || !sameDay(at, before);

const gapAbove: Record<LeadRow["kind"], Gap> = {
  time: 24,
  worktreeSetup: 16,
  arrival: 24,
  bubble: 24,
  queued: 24,
  rule: 24,
  compacting: 24,
  said: 16,
  text: 16,
  step: 16,
  explored: 16,
  delegation: 16,
  delegates: 16,
  plan: 16,
  handoff: 16,
  link: 16,
  render: 16,
  ask: 16,
  status: 12,
  ended: 12,
  loading: 12,
  sent: 6,
};

const opensExchange = new Set<LeadRow["kind"]>(["time", "worktreeSetup", "arrival", "bubble", "rule", "compacting"]);

function gapBetween(previous: LeadRow | undefined, kind: LeadRow["kind"], inset: boolean, opensTurn: boolean): Gap {
  if (!previous) return 0;
  if (inset && previous.inset) return 4;
  if (inset) return previous.kind === "said" ? 24 : 8;
  if (previous.kind === "time") return 16;
  if (previous.kind === "ask" && !opensExchange.has(kind)) return kind === "ask" ? 8 : 16;
  if (opensTurn) return 24;
  if (opensExchange.has(previous.kind)) return 16;
  return previous.inset && kind === "sent" ? 12 : gapAbove[kind];
}

function follow(above: LeadRow | undefined, row: LeadRow): LeadRow {
  const gap = gapBetween(above, row.kind, row.inset === true, true);
  if (row.kind === "status") return row.lead === gap ? row : { ...row, lead: gap };
  return row.gap === gap ? row : { ...row, gap };
}

class Page implements RowSink {
  readonly rows: LeadRow[] = [];
  readonly root: string | undefined;
  inset = false;
  private readonly above: LeadRow | undefined;

  constructor(root: string | undefined, above: LeadRow | undefined) {
    this.root = root;
    this.above = above;
  }

  add(row: Gapless<LeadRow>) {
    const last = this.rows.at(-1);
    const gap = gapBetween(last ?? this.above, row.kind, this.inset, !last);
    if (this.inset) this.rows.push(Object.assign(row, { gap, inset: true as const }));
    else this.rows.push(Object.assign(row, row.kind === "status" ? { gap: 0 as const, lead: gap } : { gap }));
  }

  hangTools(at: number, gap: Gap) {
    const [said, below] = [this.rows[at - 1], this.rows[at]];
    if (said?.kind !== "said" || !below) return;
    this.rows[at - 1] = { ...said, toolsBelow: true };
    this.rows[at] = { ...below, gap, tools: { itemId: said.itemId, steps: said.steps } };
  }
}

type News = { heard: ChatOutcomeView } | { sent: SentChat };
type Shown = { item: ItemLayout; from: string[] };
type Part = { mark?: ItemLayout; shown: Shown[]; chats?: Map<string, SentChat>; firstSent?: string };
type Split = { parts: [Part, ...Part[]]; late: ItemLayout[]; steps: ItemLayout[]; news: News[]; omits: boolean };

function sentChat(item: ItemLayout): SentChat | undefined {
  if (!item.childThreadId) return undefined;
  const sent = isDelegation(item) || (item.kind === "generic" && s1ToolName(item.tool, item.target || undefined) === "s1_thread_send");
  if (!sent) return undefined;
  return { itemId: item.itemId, threadId: item.childThreadId, envId: item.childEnvironmentId ?? undefined, latest: true };
}

const isAsk = (item: ItemLayout) => item.kind === "ask" || item.kind === "question" || item.kind === "secretRequest";

const isCard = (item: ItemLayout) => staysOpen(item) || isProviderFailure(item);

const speaks = (item: ItemLayout) => item.kind === "agentMsg" || item.kind === "sentMessage";

function split(items: ItemLayout[], places: Map<string, Place>, endedAt: number | undefined): Split {
  let part: Part = { shown: [] };
  let from: string[] = [];
  let omits = false;
  const parts: Split["parts"] = [part];
  const late: ItemLayout[] = [];
  const steps: ItemLayout[] = [];
  const news: News[] = [];
  const say = (item: ItemLayout) => {
    part.shown.push({ item, from });
    from = [];
  };
  for (const item of items) {
    omits ||= item.omitsSteps;
    if (item.kind === "agentMsg") {
      const place = places.get(item.itemId);
      if (place === "message") say(item);
      else if (place === "process") steps.push(item);
    } else if (item.kind === "sentMessage") say(item);
    else if (works(item)) {
      if (shownElsewhere(item)) continue;
      const chat = sentChat(item);
      if (!chat) steps.push(item);
      else {
        news.push({ sent: chat });
        part.chats ??= new Map();
        part.chats.set(chat.threadId, chat);
        part.firstSent ??= chat.itemId;
      }
    } else if (landmark(item)) {
      part = { mark: item, shown: [] };
      parts.push(part);
      from = [];
    } else if (isAsk(item)) {
      if (endedAt !== undefined && item.createdAt > endedAt) {
        late.push(item);
        continue;
      }
      if (part.chats) {
        part = { shown: [] };
        parts.push(part);
      }
      part.shown.push({ item, from: [] });
    } else if (item.kind === "userMsg") {
      for (const outcome of item.wokenBy) {
        news.push({ heard: outcome });
        if (!from.includes(outcome.threadId)) from.push(outcome.threadId);
      }
    } else if (isCard(item)) part.shown.push({ item, from: [] });
    else if (item.systemCode !== "sideChatContext") steps.push(item);
  }
  return { parts, late, steps, news, omits };
}

function lastWords(parts: Part[]): ItemLayout | undefined {
  for (const part of parts.toReversed()) {
    const words = part.shown.findLast(({ item }) => speaks(item))?.item;
    if (words || part.mark) return words;
  }
  return undefined;
}

function statusOf(items: ItemLayout[], places: Map<string, Place>): { doing: Doing; hold: boolean } | undefined {
  if (items.some((item) => item.blocks)) return undefined;
  const last = items.at(-1);
  const hold = !!last && (places.get(last.itemId) === "message" || last.blocks === false);
  if (hold && (isLive(last) || last.phase === "answer")) return undefined;
  return { doing: doingIn(items, places), hold };
}

function addSent(page: Page, part: Part) {
  if (!part.chats) return;
  page.add({ kind: "sent", key: `sent:${part.firstSent}`, chats: [...part.chats.values()] });
  page.hangTools(page.rows.length - 1, gapAbove.sent);
}

const addAsk = (page: Page, { itemId }: ItemLayout) => page.add({ kind: "ask", key: `ask:${itemId}`, itemId });

function addLate(page: Page, late: ItemLayout[], endedAt: number) {
  let shownAt = endedAt;
  for (const item of late) {
    if (apart(item.createdAt, shownAt)) page.add({ kind: "time", key: `time:${item.itemId}`, at: item.createdAt });
    addAsk(page, item);
    shownAt = item.createdAt;
  }
}

function addCompactTurn(page: Page, command: ItemLayout, steps: ItemLayout[]) {
  const receipt = steps.find(compaction);
  if (receipt && !isLive(receipt)) addCompaction(page, receipt, bubbleKey(command));
  else page.add({ kind: "compacting", key: bubbleKey(command) });
}

function addTurn(page: Page, turnId: string, items: ItemLayout[], turn: TurnView | undefined, isToggled: RowInput["isToggled"]): News[] {
  const places = placeMessages(items, turn);
  const endedAt = turn?.endedAt ?? undefined;
  const { parts, late, steps: work, news, omits } = split(items, places, endedAt);
  const command = parts.find(({ mark }) => mark && asks(mark) && asksToCompact(mark))?.mark;
  if (command) {
    addCompactTurn(page, command, work);
    for (const item of items) if (isAsk(item)) addAsk(page, item);
    return [];
  }
  const running = !!turn && endedAt === undefined;
  const stoppedAfterMs = turn && endedAt !== undefined && turn.stopReason === "cancelled" ? Math.max(0, endedAt - turn.startedAt) : undefined;
  const open = isToggled(turnKey(turnId));
  const steps = omits || work.length ? { turnId, open } : undefined;
  const last = parts.at(-1);
  const carrier = running || stoppedAfterMs !== undefined ? undefined : lastWords(parts);
  const status = running ? statusOf(items, places) : undefined;
  const wanted = open || parts.some((part) => part.mark?.kind === "userMsg");
  const addSteps = (part: Part) => {
    if (!steps?.open) return;
    const first = page.rows.length;
    page.inset = true;
    if (omits) page.add({ kind: "loading", key: `loading:${turnId}`, turnId });
    processRows(page, work, isToggled, work.some(speaks) ? "grouped" : "flat");
    page.inset = false;
    if (part.chats && part.shown.at(-1)?.item === carrier) page.hangTools(first, 8);
  };
  for (const part of parts) {
    if (part.mark && !part.mark.answersAsk) addLandmark(page, part.mark);
    for (const { item, from } of part.shown) {
      if (isAsk(item)) addAsk(page, item);
      else if (isProviderFailure(item)) page.add({ kind: "step", key: `step:${item.itemId}`, itemId: item.itemId, nested: false });
      else if (speaks(item)) page.add({ kind: "said", key: `said:${item.itemId}`, itemId: item.itemId, from, steps: item === carrier ? steps : undefined });
      else processRows(page, [item], isToggled, "grouped");
      if (item === carrier) addSteps(part);
    }
    if (part === last && !carrier) {
      if (status) page.add({ kind: "status", key: `status:${turnId}`, lead: 0, turnId, ...status, steps });
      else if (!running && (stoppedAfterMs !== undefined || (steps && wanted))) page.add({ kind: "ended", key: `ended:${turnId}`, stoppedAfterMs, steps });
      if (page.rows.length) addSteps(part);
    }
    addSent(page, part);
  }
  if (endedAt !== undefined) addLate(page, late, endedAt);
  return news;
}

function same(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (Array.isArray(a) && Array.isArray(b)) return a.length === b.length && a.every((value, index) => same(value, b[index]));
  if (!a || !b || typeof a !== "object" || typeof b !== "object" || a instanceof Map || b instanceof Map) return false;
  const [left, right] = [Object.entries(a), new Map(Object.entries(b))];
  return left.length === right.size && left.every(([key, value]) => right.has(key) && same(value, right.get(key)));
}

function settle(rows: LeadRow[], before: LeadRow[]): LeadRow[] {
  const known = new Map(before.map((row) => [row.key, row]));
  return rows.map((row) => {
    const kept = known.get(row.key);
    return kept && row.kind !== "sent" && same(kept, row) ? kept : row;
  });
}

type Frame = { root?: string; turn?: TurnView; at: number; apart: boolean };
type Held = Frame & { items: ItemLayout[]; toggles: [key: string, open: boolean][]; rows: LeadRow[]; news: News[] };

function holds(held: Held, items: ItemLayout[], frame: Frame, isToggled: RowInput["isToggled"]): boolean {
  const { turn } = frame;
  if (held.root !== frame.root || held.at !== frame.at || held.apart !== frame.apart) return false;
  if (held.turn?.startedAt !== turn?.startedAt || held.turn?.endedAt !== turn?.endedAt || held.turn?.stopReason !== turn?.stopReason) return false;
  if (held.items !== items && (held.items.length !== items.length || items.some((item, index) => item !== held.items[index]))) return false;
  return held.toggles.every(([key, open]) => isToggled(key) === open);
}

function buildTurn(turnId: string, items: ItemLayout[], frame: Frame, isToggled: RowInput["isToggled"], above: LeadRow | undefined): Held {
  const time: LeadRow | undefined = frame.apart ? { kind: "time", key: `time:${turnId}`, gap: above ? 24 : 0, at: frame.at } : undefined;
  const page = new Page(frame.root, time ?? above);
  const toggles: Held["toggles"] = [];
  const news = addTurn(page, turnId, items, frame.turn, (key) => {
    const open = isToggled(key);
    toggles.push([key, open]);
    return open;
  });
  if (time && page.rows.length) page.rows.unshift(time);
  return { ...frame, items, toggles, rows: page.rows, news };
}

type SentRow = Extract<LeadRow, { kind: "sent" }>;

export function createLeadProjector() {
  const grouping = createGrouping();
  let known = new Map<string, Held>();
  let hung = new Map<string, SentRow>();
  return (input: RowInput): LeadRow[] => {
    const turns = new Map(input.turns.map((turn) => [turn.turnId, turn]));
    const held = new Map<string, Held>();
    const newest = new Map<string, SentChat>();
    const sent = new Map<SentChat, SentChat>();
    const hangsAt: number[] = [];
    const rows: LeadRow[] = [];
    let shownAt: number | undefined;
    for (const { turnId, items } of grouping(input, turns)) {
      const [first] = items;
      if (!first) continue;
      const turn = turns.get(turnId);
      const at = turn?.startedAt ?? first.createdAt;
      const frame: Frame = { root: input.root, turn, at, apart: shownAt === undefined || apart(at, shownAt) };
      const above = rows.at(-1);
      const before = known.get(first.itemId);
      let page = before;
      if (!page || !holds(page, items, frame, input.isToggled)) {
        page = buildTurn(turnId, items, frame, input.isToggled, above);
        if (before) page.rows = settle(page.rows, before.rows);
      }
      page.items = items;
      held.set(first.itemId, page);
      for (const entry of page.news) {
        if ("sent" in entry) {
          const chat = { ...entry.sent };
          const older = newest.get(chat.threadId);
          if (older) older.latest = false;
          newest.set(chat.threadId, chat);
          sent.set(entry.sent, chat);
        } else {
          const chat = newest.get(entry.heard.threadId);
          if (chat && entry.heard.text) chat.outcome = entry.heard;
        }
      }
      const [opening] = page.rows;
      if (!opening) continue;
      page.rows[0] = follow(above, opening);
      for (const row of page.rows) {
        if (row.kind === "sent") hangsAt.push(rows.length);
        rows.push(row);
      }
      const last = items.at(-1);
      shownAt = Math.max(turn?.endedAt ?? at, last && isAsk(last) ? last.createdAt : at);
    }
    const hangs = new Map<string, SentRow>();
    for (const index of hangsAt) {
      const row = rows[index];
      if (row?.kind !== "sent") continue;
      const next = { ...row, chats: row.chats.map((chat) => sent.get(chat) ?? chat) };
      const kept = hung.get(row.key);
      const settled = kept && same(kept, next) ? kept : next;
      rows[index] = settled;
      hangs.set(row.key, settled);
    }
    known = held;
    hung = hangs;
    return input.setup ? placeSetup(rows) : rows;
  };
}
