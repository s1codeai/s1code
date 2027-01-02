import type { ChatOutcomeView, ItemLayout, TurnView } from "../../../store/types";
import {
  addCompaction, addLandmark, asksToCompact, bubbleKey, compaction, createGrouping, goalSaved, isDelegation, isLive, isProviderFailure, landmark,
  placeSetup, processRows, staysOpen, turnKey,
  type Gap, type Gapless, type PartRow, type RowInput, type RowSink,
} from "../../thread/rows";
import { s1ToolName, shownElsewhere } from "../../thread/s1tools";
import { doingIn, type Doing } from "./doing";
import { asks, placeMessages, works, type Place } from "./messages";

export type SentChat = { itemId: string; threadId: string; envId?: string; outcome?: ChatOutcomeView; latest: boolean };

export type Steps = { turnId: string; open: boolean };

export type LeadRow = (
  | PartRow
  | { kind: "time"; key: string; gap: Gap; at: number }
  | { kind: "said"; key: string; gap: Gap; itemId: string; from: string[]; steps?: Steps }
  | { kind: "status"; key: string; gap: Gap; lead: Gap; turnId: string; doing: Doing; hold: boolean; steps?: Steps }
  | { kind: "loading"; key: string; gap: Gap; turnId: string }
  | { kind: "ended"; key: string; gap: Gap; stoppedAfterMs?: number; steps?: Steps }
  | { kind: "sent"; key: string; gap: Gap; chats: SentChat[] }
  | { kind: "ask"; key: string; gap: Gap; itemId: string }
  | { kind: "files"; key: string; gap: Gap; itemIds: string[] }
  | { kind: "goal"; key: string; gap: Gap; itemId: string }
) & { inset?: true };

const MINUTE_MS = 60_000;
const PAUSE_MS = 5 * MINUTE_MS;

const sameDay = (a: number, b: number) => new Date(a).toDateString() === new Date(b).toDateString();

const sameMinute = (a: number, b: number) => Math.floor(a / MINUTE_MS) === Math.floor(b / MINUTE_MS);

type Clock = { marked?: number; spoke?: number };

function needsTime({ marked, spoke }: Clock, at: number, opens: boolean): boolean {
  if (marked === undefined || spoke === undefined || !sameDay(at, marked)) return true;
  return !sameMinute(at, marked) && (opens || at - spoke > PAUSE_MS);
}

type Side = "user" | "project" | "between";

const sideOf: Record<LeadRow["kind"], Side> = {
  bubble: "user",
  queued: "user",
  time: "between",
  worktreeSetup: "between",
  arrival: "between",
  rule: "between",
  compacting: "between",
  goal: "between",
  said: "project",
  text: "project",
  step: "project",
  explored: "project",
  delegation: "project",
  delegates: "project",
  plan: "project",
  handoff: "project",
  link: "project",
  render: "project",
  file: "project",
  files: "project",
  ask: "project",
  sent: "project",
  status: "project",
  ended: "project",
  loading: "project",
};

const quiet = new Set<LeadRow["kind"]>(["status", "ended", "loading"]);

function gapBetween(previous: LeadRow | undefined, kind: LeadRow["kind"], inset: boolean): Gap {
  if (!previous) return 0;
  if (inset) return previous.inset ? 4 : 8;
  if (previous.kind === "time") return 14;
  if (kind === "time") return 26;
  if (sideOf[kind] === "between" || sideOf[previous.kind] === "between") return 24;
  if (kind === "sent") {
    if (previous.inset) return 12;
    return previous.kind === "said" ? 2 : 6;
  }
  if (sideOf[kind] !== sideOf[previous.kind] || previous.kind === "sent" || previous.inset) return 16;
  return quiet.has(kind) || quiet.has(previous.kind) ? 12 : 6;
}

function follow(above: LeadRow | undefined, row: LeadRow): LeadRow {
  const gap = gapBetween(above, row.kind, row.inset === true);
  if (row.kind === "status") return row.lead === gap ? row : { ...row, lead: gap };
  return row.gap === gap ? row : { ...row, gap };
}

class Page implements RowSink {
  readonly rows: LeadRow[] = [];
  readonly root: string | undefined;
  inset = false;
  clock: Clock;
  private readonly above: LeadRow | undefined;

  constructor(root: string | undefined, above: LeadRow | undefined, clock: Clock) {
    this.root = root;
    this.above = above;
    this.clock = clock;
  }

  add(row: Gapless<LeadRow>) {
    const last = this.rows.at(-1);
    const gap = gapBetween(last ?? this.above, row.kind, this.inset);
    if (this.inset) this.rows.push(Object.assign(row, { gap, inset: true as const }));
    else this.rows.push(Object.assign(row, row.kind === "status" ? { gap: 0 as const, lead: gap } : { gap }));
  }

  mark(item: ItemLayout, startedAt = item.createdAt) {
    const opens = asks(item);
    const at = Math.max(item.createdAt, startedAt, this.clock.spoke ?? 0);
    const marks = needsTime(this.clock, at, opens);
    if (marks) this.add({ kind: "time", key: `time:${opens ? bubbleKey(item) : item.itemId}`, at });
    this.clock = { marked: marks ? at : this.clock.marked, spoke: at };
  }
}

type News = { heard: ChatOutcomeView } | { sent: SentChat };
type Shown = { item: ItemLayout; from: string[] };
type Part = { mark?: ItemLayout; shown: Shown[]; chats?: Map<string, SentChat>; firstSent?: ItemLayout };
type Split = { parts: [Part, ...Part[]]; late: ItemLayout[]; steps: ItemLayout[]; news: News[]; omits: boolean };

function sentChat(item: ItemLayout): SentChat | undefined {
  if (!item.childThreadId) return undefined;
  const sent = isDelegation(item) || (item.kind === "generic" && s1ToolName(item.tool, item.target || undefined) === "s1_thread_send");
  if (!sent) return undefined;
  return { itemId: item.itemId, threadId: item.childThreadId, envId: item.childEnvironmentId ?? undefined, latest: true };
}

const isAsk = (item: ItemLayout) => item.kind === "ask" || item.kind === "question" || item.kind === "secretRequest";

const isCard = (item: ItemLayout) => staysOpen(item) || isProviderFailure(item) || goalSaved(item);

const saysAtOnce = (item: ItemLayout) => item.kind === "sentMessage" || item.kind === "taskNews";

const speaks = (item: ItemLayout) => item.kind === "agentMsg" || saysAtOnce(item);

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
    } else if (saysAtOnce(item)) say(item);
    else if (works(item)) {
      if (shownElsewhere(item)) continue;
      const chat = sentChat(item);
      if (!chat) steps.push(item);
      else {
        news.push({ sent: chat });
        part.chats ??= new Map();
        part.chats.set(chat.threadId, chat);
        part.firstSent ??= item;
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
  if (!part.chats || !part.firstSent) return;
  if (!part.mark && part.shown.length === 0) page.mark(part.firstSent);
  page.add({ kind: "sent", key: `sent:${part.firstSent.itemId}`, chats: [...part.chats.values()] });
}

function addAsk(page: Page, item: ItemLayout) {
  page.mark(item);
  page.add({ kind: "ask", key: `ask:${item.itemId}`, itemId: item.itemId });
}

function addCompactTurn(page: Page, command: ItemLayout, steps: ItemLayout[]) {
  page.mark(command);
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
  const addSteps = () => {
    if (!steps?.open) return;
    page.inset = true;
    if (omits) page.add({ kind: "loading", key: `loading:${turnId}`, turnId });
    processRows(page, work, isToggled, work.some(speaks) ? "grouped" : "flat");
    page.inset = false;
  };
  for (const part of parts) {
    if (part.mark && !part.mark.answersAsk) {
      if (part.mark.kind === "userMsg") page.mark(part.mark, part === parts.find(({ mark }) => mark) ? turn?.startedAt : undefined);
      addLandmark(page, part.mark);
    }
    for (const { item, from } of part.shown) {
      if (isAsk(item)) {
        addAsk(page, item);
        continue;
      }
      const above = page.rows.at(-1);
      if (item.savedFile && above?.kind === "files") {
        above.itemIds.push(item.itemId);
        continue;
      }
      page.mark(item);
      if (isProviderFailure(item)) page.add({ kind: "step", key: `step:${item.itemId}`, itemId: item.itemId, nested: false });
      else if (speaks(item)) page.add({ kind: "said", key: `said:${item.itemId}`, itemId: item.itemId, from, steps: item === carrier ? steps : undefined });
      else if (goalSaved(item)) page.add({ kind: "goal", key: `goal:${item.itemId}`, itemId: item.itemId });
      else if (item.savedFile) page.add({ kind: "files", key: `files:${item.itemId}`, itemIds: [item.itemId] });
      else processRows(page, [item], isToggled, "grouped");
      if (item === carrier) addSteps();
    }
    if (part === last && !carrier) {
      if (status) page.add({ kind: "status", key: `status:${turnId}`, lead: 0, turnId, ...status, steps });
      else if (!running && (stoppedAfterMs !== undefined || (steps && wanted))) page.add({ kind: "ended", key: `ended:${turnId}`, stoppedAfterMs, steps });
      if (page.rows.length) addSteps();
    }
    addSent(page, part);
  }
  for (const item of late) addAsk(page, item);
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

type Frame = { root?: string; turn?: TurnView; clock: Clock };
type Held = Frame & { after: Clock; items: ItemLayout[]; toggles: [key: string, open: boolean][]; rows: LeadRow[]; news: News[] };

function holds(held: Held, items: ItemLayout[], frame: Frame, isToggled: RowInput["isToggled"]): boolean {
  const { turn } = frame;
  if (held.root !== frame.root || !same(held.clock, frame.clock)) return false;
  if (held.turn?.startedAt !== turn?.startedAt || held.turn?.endedAt !== turn?.endedAt || held.turn?.stopReason !== turn?.stopReason) return false;
  if (held.items !== items && (held.items.length !== items.length || items.some((item, index) => item !== held.items[index]))) return false;
  return held.toggles.every(([key, open]) => isToggled(key) === open);
}

function buildTurn(turnId: string, items: ItemLayout[], frame: Frame, isToggled: RowInput["isToggled"], above: LeadRow | undefined): Held {
  const page = new Page(frame.root, above, frame.clock);
  const toggles: Held["toggles"] = [];
  const news = addTurn(page, turnId, items, frame.turn, (key) => {
    const open = isToggled(key);
    toggles.push([key, open]);
    return open;
  });
  return { ...frame, after: page.clock, items, toggles, rows: page.rows, news };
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
    let clock: Clock = {};
    for (const { turnId, items } of grouping(input, turns)) {
      const [first] = items;
      if (!first) continue;
      const turn = turns.get(turnId);
      const frame: Frame = { root: input.root, turn, clock };
      const above = rows.at(-1);
      const before = known.get(first.itemId);
      let page = before;
      if (!page || !holds(page, items, frame, input.isToggled)) {
        page = buildTurn(turnId, items, frame, input.isToggled, above);
        if (before) page.rows = settle(page.rows, before.rows);
      }
      page.items = items;
      clock = page.after;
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
