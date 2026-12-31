import { expect, test } from "nsh/test";
import type { ItemLayout, TurnView } from "../../store/types";
import { createLeadProjector } from "./leadRows";
import type { Row } from "./rows";

const MINUTE = 60_000;

function chatOf(turnId: string, startedAt: number, stopReason?: TurnView["stopReason"]) {
  const turn = { turnId, startedAt, endedAt: startedAt + MINUTE, stopReason } as TurnView;
  let serial = 0;
  const item = (kind: ItemLayout["kind"], extra: Partial<ItemLayout> = {}): ItemLayout => ({
    itemId: `${turnId}${serial++}`, turnId, kind, status: "completed", text: "", images: [], attachments: [], createdAt: startedAt + serial,
    target: "", path: "", tool: "", webSearch: false, wake: false, wokenBy: [], ...extra,
  });
  return {
    turn, item,
    says: (text: string) => item("agentMsg", { text }),
    asks: (text: string) => item("userMsg", { text }),
    sends: (threadId: string) => item("delegation", { childThreadId: threadId, target: threadId }),
    follows: (threadId: string) => item("generic", { childThreadId: threadId, tool: "mcp__s1code__s1_thread_send" }),
    wakes: (...results: [threadId: string, text: string][]) =>
      item("userMsg", { wake: true, wokenBy: results.map(([threadId, text]) => ({ threadId, text, status: "completed" as const })) }),
    runs: (status: ItemLayout["status"] = "completed") => item("execCommand", { status, target: "cargo test" }),
  };
}

function show(turns: TurnView[], items: ItemLayout[], open: string[] = [], project = createLeadProjector()): Row[] {
  const known = new Map(items.map(item => [item.itemId, item]));
  return project({ ids: items.map(item => item.itemId), item: id => known.get(id), turns, isToggled: key => open.includes(key) });
}

const kinds = (rows: Row[]) => rows.map(row => row.kind);
const sent = (rows: Row[]) => rows.flatMap(row => row.kind === "sent" ? [row.chats.map(chat => [chat.threadId, chat.latest, chat.outcome?.text])] : []);

test("a lead shows messages with the chats they sent out, and keeps its steps behind the message", () => {
  const a = chatOf("a", 0);
  const items = [a.asks("Make it fast"), a.says("Looking"), a.runs(), a.sends("cache"), a.sends("scroll"), a.says("Two pieces, both started.")];
  const rows = show([a.turn], items);
  expect(kinds(rows)).toEqual(["time", "bubble", "said", "sent"]);
  expect(sent(rows)).toEqual([[["cache", true, undefined], ["scroll", true, undefined]]]);
  const open = show([a.turn], items, ["turn:a"]);
  expect(kinds(open)).toEqual(["time", "bubble", "said", "text", "step", "sent"]);
  expect(open.filter(row => row.inset).map(row => row.kind)).toEqual(["text", "step"]);
  const unread = show([a.turn], items.filter(item => item.kind !== "execCommand"), ["turn:a"]);
  expect(kinds(unread)).toEqual(["time", "bubble", "said", "process", "text", "sent"]);
});

test("a wake names its chats, a quiet one leaves nothing, and a follow-up keeps the older result in place", () => {
  const [a, quiet, b, c] = [chatOf("a", 0), chatOf("q", 5 * MINUTE), chatOf("b", 40 * MINUTE), chatOf("c", 45 * MINUTE)];
  const items = [
    a.asks("Make it fast"), a.sends("cache"), a.sends("scroll"), a.says("Started."),
    quiet.wakes(["scroll", "Still measuring"]), quiet.runs(),
    b.wakes(["cache", "380 ms faster"]), b.says("The cache needs a decision."),
    c.asks("Delete it"), c.follows("cache"), c.follows("cache"), c.says("Same chat goes on."),
  ];
  const project = createLeadProjector();
  const rows = show([a.turn, quiet.turn, b.turn, c.turn], items, [], project);
  expect(kinds(rows)).toEqual(["time", "bubble", "said", "sent", "time", "said", "bubble", "said", "sent"]);
  expect(rows.flatMap(row => row.kind === "said" ? [row.from] : [])).toEqual([[], ["cache"], []]);
  expect(sent(rows)).toEqual([[["cache", false, "380 ms faster"], ["scroll", true, "Still measuring"]], [["cache", true, undefined]]]);
  const again = show([a.turn, quiet.turn, b.turn, c.turn], items, [], project);
  expect(again.every((row, index) => row === rows[index])).toBe(true);
});

test("questions, failures and a stop stay in sight while everything else folds", () => {
  const a = chatOf("a", 0, "cancelled");
  const items = [a.asks("Go"), a.item("question"), a.runs(), a.item("system", { systemCode: "agentError" })];
  expect(kinds(show([a.turn], items))).toEqual(["time", "bubble", "step", "step", "worked"]);
});

test("a running turn shows what it says and one line for what it does", () => {
  const a = chatOf("a", 0);
  const turn = { ...a.turn, endedAt: undefined };
  const items = [a.asks("Go"), a.says("Looking first."), a.runs(), a.sends("cache"), a.runs("running")];
  const rows = show([turn], items);
  expect(kinds(rows)).toEqual(["time", "bubble", "said", "sent", "explored"]);
  expect(kinds(show([turn], items.slice(0, 1)))).toEqual(["time", "bubble", "thinking"]);
});
