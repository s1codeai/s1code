import { expect, test } from "nsh/test";
import type { ItemLayout, TurnView } from "../../../store/types";
import { createLeadProjector, type LeadRow } from "./rows";
import { chatOf, MINUTE } from "./testChat";

type Chat = ReturnType<typeof chatOf>;

const running = (chat: Chat): TurnView => ({ ...chat.turn, endedAt: undefined });

function show(turns: TurnView[], items: ItemLayout[], open: string[] = [], project = createLeadProjector()): LeadRow[] {
  const known = new Map(items.map((item) => [item.itemId, item]));
  return project({ ids: items.map((item) => item.itemId), item: (id) => known.get(id), turns, isToggled: (key) => open.includes(key) });
}

const kinds = (rows: LeadRow[]) => rows.map((row) => row.kind);
const texts = (rows: LeadRow[], items: ItemLayout[]) =>
  rows.flatMap((row) => (row.kind === "said" ? [items.find((item) => item.itemId === row.itemId)?.text] : []));
const sent = (rows: LeadRow[]) => rows.flatMap((row) => (row.kind === "sent" ? [row.chats.map((chat) => [chat.threadId, chat.latest, chat.outcome?.text])] : []));
const status = (rows: LeadRow[]) => rows.find((row) => row.kind === "status");
const above = (rows: LeadRow[]) => rows.map((row) => [row.kind, row.kind === "status" ? row.lead : row.gap]);

test("notes between commands stay out of sight while a turn runs and after it", () => {
  const a = chatOf("a", 0);
  const items = [a.asks("Why the gaps?"), a.says("I look at two places."), a.runs()];
  for (let note = 0; note < 5; note++) items.push(a.says(`Note ${note}.`), a.runs());
  expect(kinds(show([running(a)], items))).toEqual(["time", "bubble", "said", "status"]);
  expect(texts(show([running(a)], items), items)).toEqual(["I look at two places."]);
  const ended = [...items, a.says("Both found.")];
  expect(kinds(show([a.turn], ended))).toEqual(["time", "bubble", "said", "said"]);
  expect(texts(show([a.turn], ended), ended)).toEqual(["I look at two places.", "Both found."]);
});

test("the space between rows is what the eye sees, with nothing kept for hidden controls", () => {
  const [a, b, c] = [chatOf("a", 0), chatOf("b", 5 * MINUTE), chatOf("c", 40 * MINUTE)];
  const items = [
    a.asks("Make it fast"), a.says("Looking"), a.runs(), a.sends("cache"), a.runs("running"),
  ];
  expect(above(show([running(a)], items))).toEqual([["time", 0], ["bubble", 14], ["said", 16], ["status", 12], ["sent", 6]]);
  expect(above(show([running(a)], items.slice(0, 1)))).toEqual([["time", 0], ["bubble", 14], ["status", 16]]);
  const more = [
    ...items.slice(0, 4), a.says("Started."),
    b.wakes(["cache", "Faster"]), b.says("The cache is done."),
    c.asks("Thanks"), c.says("Anything else?"), c.asks("No"), c.says("Fine."),
  ];
  expect(above(show([a.turn, b.turn, c.turn], more))).toEqual([
    ["time", 0], ["bubble", 14], ["said", 16], ["said", 6], ["sent", 2],
    ["said", 16],
    ["time", 26], ["bubble", 14], ["said", 16], ["bubble", 16], ["said", 16],
  ]);
});

test("rows keep their order and their keys from the running turn to the ended one", () => {
  const a = chatOf("a", 0);
  const items = [
    a.asks("Make it fast"), a.says("Looking"), a.runs(), a.says("note"), a.sends("cache"), a.runs(), a.sends("scroll"), a.follows("cache"),
    a.says("Two causes", { substantial: true }), a.runs(), a.asks("And the list?"), a.says("Sure"), a.sends("list"), a.runs(), a.says("All started."),
  ];
  const project = createLeadProjector();
  let shown: string[] = [];
  const check = (rows: LeadRow[]) => {
    const keys = rows.filter((row) => row.kind !== "status").map((row) => row.key);
    expect(keys.filter((key) => shown.includes(key))).toEqual(shown);
    shown = keys;
  };
  for (let count = 1; count <= items.length; count++) check(show([running(a)], items.slice(0, count), [], project));
  check(show([a.turn], items, [], project));
  expect(shown.length).toBe(9);
});

test("news of a task is a message of its own, also when the turn it came after said nothing", () => {
  const a = chatOf("a", 0);
  const items = [a.wakes(["cache", "Faster"]), a.runs(), a.item("taskNews", {})];
  expect(kinds(show([a.turn], items))).toContain("said");
  expect(show([a.turn], items).filter((row) => row.kind === "said")).toHaveLength(1);
});

test("one line says what the project does, and only while it does something", () => {
  const a = chatOf("a", 0);
  const line = (items: ItemLayout[]) => {
    const row = status(show([running(a)], items));
    return row?.kind === "status" ? [row.doing.work, row.doing.live, row.hold] : undefined;
  };
  const opening = [a.asks("Go"), a.says("Looking")];
  expect(line(opening.slice(0, 1))).toEqual(["thinking", false, false]);
  expect(line([opening[0]!, a.says("Look", { status: "running" })])).toBeUndefined();
  expect(line(opening)).toEqual(["thinking", false, true]);
  expect(line([...opening, a.thinks()])).toEqual(["thinking", false, false]);
  expect(line([...opening, a.reads("running")])).toEqual(["reading", true, false]);
  expect(line([...opening, a.reads(), a.runs("running")])).toEqual(["running", true, false]);
  expect(line([...opening, a.runs(), a.says("Two", { status: "running" })])).toEqual(["writing", true, false]);
  expect(line([...opening, a.runs(), a.says("Two", { status: "running", phase: "answer" })])).toBeUndefined();
  expect(line([...opening, a.runs(), a.says("Two", { phase: "answer" })])).toBeUndefined();
  expect(line([...opening, a.runs(), a.says("note", { status: "running", phase: "commentary" })])).toEqual(["running", false, false]);
  expect(line([...opening, a.item("question", { status: "running", blocks: true })])).toBeUndefined();
  expect(line([...opening, a.item("secretRequest", { status: "pending", blocks: true })])).toBeUndefined();
  expect(line([...opening, a.runs("pending"), a.wants({ blocks: true })])).toBeUndefined();
  expect(line([...opening, a.runs("running"), a.wants({ childThreadId: "cache" })])).toEqual(["running", true, false]);
  expect(line([...opening, a.item("question", { status: "pending" }), a.runs("running")])).toEqual(["running", true, false]);
  expect(line([...opening, a.item("question", { blocks: false })])).toEqual(["thinking", false, true]);
  expect(line([...opening, a.item("question", { blocks: false }), a.runs("running")])).toEqual(["running", true, false]);
  expect(line([...opening, a.runs("running"), a.wants({ status: "completed", childThreadId: "cache" })])).toEqual(["running", true, false]);
  expect(line([...opening, a.item("generic", { tool: "context_compaction", status: "running" })])).toEqual(["compacting", true, false]);
  expect(show([a.turn], opening).some((row) => row.kind === "status")).toBe(false);
});

test("the opened steps hold the notes and stay open when the answer comes", () => {
  const a = chatOf("a", 0);
  const items = [a.asks("Make it fast"), a.says("Looking"), a.runs(), a.sends("cache"), a.says("note"), a.runs()];
  const during = show([running(a)], items, ["turn:a"]);
  expect(kinds(during)).toEqual(["time", "bubble", "said", "status", "step", "text", "step", "sent"]);
  expect(during.filter((row) => row.inset).map((row) => row.gap)).toEqual([8, 4, 4]);
  const ended = [...items, a.says("Started.")];
  const after = show([a.turn], ended, ["turn:a"]);
  expect(kinds(after)).toEqual(["time", "bubble", "said", "said", "step", "text", "step", "sent"]);
  expect(after.filter((row) => row.inset).map((row) => row.gap)).toEqual([8, 4, 4]);
  expect(kinds(show([a.turn], ended))).toEqual(["time", "bubble", "said", "said", "sent"]);
  const alone = show([a.turn], [a.asks("Make it fast"), a.says("Looking"), a.runs(), a.says("Done.")], ["turn:a"]);
  expect(alone.at(-1)?.gap).toBe(8);
  const writing = show([running(a)], [...items, a.says("Star", { status: "running" })], ["turn:a"]);
  expect(kinds(writing)).toEqual(["time", "bubble", "said", "status", "step", "text", "step", "sent"]);
});

test("a page that left steps out asks for them once they are opened", () => {
  const a = chatOf("a", 0);
  const items = [a.asks("Make it fast"), a.says("Looking", { omitsSteps: true }), a.says("Found it.")];
  expect(kinds(show([a.turn], items))).toEqual(["time", "bubble", "said", "said"]);
  expect(kinds(show([a.turn], items, ["turn:a"]))).toEqual(["time", "bubble", "said", "said", "loading"]);
  const plain = show([a.turn], [a.asks("Hi"), a.says("Hi")]);
  expect(plain.some((row) => row.kind === "said" && row.steps)).toBe(false);
});

test("a wake names its chats, a quiet one leaves nothing, and a follow-up keeps the older result in place", () => {
  const [a, quiet, b, c] = [chatOf("a", 0), chatOf("q", 5 * MINUTE), chatOf("b", 40 * MINUTE), chatOf("c", 45 * MINUTE)];
  const items = [
    a.asks("Make it fast"), a.sends("cache"), a.sends("scroll"), a.says("Started."),
    quiet.wakes(["scroll", "Still measuring"]), quiet.says("Nothing to say yet."), quiet.runs(),
    b.wakes(["cache", "380 ms faster"]), b.says("Reading the result."), b.runs(), b.says("The cache needs a decision."),
    c.asks("Delete it"), c.follows("cache"), c.follows("cache"), c.says("Same chat goes on."),
  ];
  const turns = [a.turn, quiet.turn, b.turn, c.turn];
  const project = createLeadProjector();
  const rows = show(turns, items, [], project);
  expect(kinds(rows)).toEqual(["time", "bubble", "said", "sent", "time", "said", "time", "bubble", "said", "sent"]);
  expect(rows.flatMap((row) => (row.kind === "said" ? [row.from] : []))).toEqual([[], ["cache"], []]);
  expect(sent(rows)).toEqual([[["cache", false, "380 ms faster"], ["scroll", true, "Still measuring"]], [["cache", true, undefined]]]);
  const again = show(turns, items, [], project);
  expect(again.every((row, index) => row === rows[index])).toBe(true);
  const heard = show(turns.slice(0, 1), items.slice(0, 4), [], project);
  expect(sent(heard)).toEqual([[["cache", true, undefined], ["scroll", true, undefined]]]);
});

test("a chat keeps its result and its row while the turn that sent it goes on", () => {
  const a = chatOf("a", 0);
  const items = [a.asks("Go"), a.says("Looking"), a.sends("cache"), a.wakes(["cache", "Faster"]), a.runs("running")];
  const project = createLeadProjector();
  const hangs = (rows: LeadRow[]) => rows.find((row) => row.kind === "sent");
  const before = show([running(a)], items, [], project);
  const after = show([running(a)], [...items, a.reads("running")], [], project);
  expect(sent(after)).toEqual([[["cache", true, "Faster"]]]);
  expect(hangs(after) === hangs(before)).toBe(true);
});

test("a chat that wakes a working project is named at the message that follows it", () => {
  const a = chatOf("a", 0);
  const items = [a.asks("Go"), a.says("Looking"), a.runs(), a.wakes(["cache", "Faster"]), a.runs(), a.says("The cache is done.")];
  expect(show([a.turn], items).flatMap((row) => (row.kind === "said" ? [row.from] : []))).toEqual([[], ["cache"]]);
});

test("a turn that was stopped or failed shows that and no note", () => {
  const stopped = chatOf("a", 0, "cancelled");
  const items = [stopped.asks("Go"), stopped.runs(), stopped.says("note"), stopped.runs()];
  const rows = show([stopped.turn], items);
  expect(kinds(rows)).toEqual(["time", "bubble", "ended"]);
  expect(rows.at(-1)).toEqual({ kind: "ended", key: "ended:a", gap: 16, stoppedAfterMs: MINUTE, steps: { turnId: "a", open: false } });
  expect(kinds(show([stopped.turn], items, ["turn:a"]))).toEqual(["time", "bubble", "ended", "step", "text", "step"]);
  const failed = chatOf("b", 0, "failed");
  const broken = [failed.asks("Go"), failed.says("Looking"), failed.runs(), failed.says("note"), failed.item("system", { systemCode: "agentError" })];
  expect(kinds(show([failed.turn], broken))).toEqual(["time", "bubble", "said", "step"]);
  expect(texts(show([failed.turn], broken), broken)).toEqual(["Looking"]);
});

test("the time stands above what the user says and after a pause, once a minute", () => {
  const marks = (items: ItemLayout[], turns: TurnView[]) => show(turns, items).flatMap((row) => (row.kind === "time" ? [Math.round(row.at / MINUTE)] : []));
  const [a, b, c, d] = [chatOf("a", 0), chatOf("b", 2 * MINUTE), chatOf("c", 4 * MINUTE), chatOf("d", 30 * MINUTE)];
  const items = [a.asks("Go"), a.says("Looking"), a.asks("And the list?"), a.says("Sure"), b.wakes(["cache", "Faster"]), b.says("Done."), c.asks("Thanks"), c.says("Anything else?")];
  const turns = [a.turn, b.turn, c.turn];
  expect(marks(items, turns)).toEqual([0, 4]);
  expect(marks([...items, c.runs(), c.says("Found it.", { createdAt: 12 * MINUTE })], turns)).toEqual([0, 4, 12]);
  expect(marks([...items, d.wakes(["cache", "Faster"]), d.sends("scroll")], [...turns, d.turn])).toEqual([0, 4, 30]);
});

test("a request takes its place when it is made and keeps it once it is settled", () => {
  const a = chatOf("a", 0);
  const before = [a.asks("Make it fast"), a.says("Looking"), a.runs(), a.sends("cache")];
  const card = a.wants({ childThreadId: "cache" });
  const settled: ItemLayout = { ...card, status: "completed" };
  const project = createLeadProjector();
  const shown = (turn: TurnView, items: ItemLayout[]) => show([turn], items, [], project).map((row) => row.key.replace(/\d+$/, ""));
  expect(kinds(show([running(a)], before))).toEqual(["time", "bubble", "said", "status", "sent"]);
  const waiting = shown(running(a), [...before, card]);
  expect(waiting).toEqual(["time:bubble:a", "bubble:a", "said:a", "sent:a", "ask:a", "status:a"]);
  expect(shown(running(a), [...before, settled])).toEqual(waiting);
  const more = [a.runs(), a.sends("scroll"), a.says("Both are on it.")];
  expect(shown(running(a), [...before, settled, ...more.slice(0, 2)])).toEqual([...waiting, "sent:a"]);
  expect(shown(a.turn, [...before, settled, ...more])).toEqual(["time:bubble:a", "bubble:a", "said:a", "sent:a", "ask:a", "said:a", "sent:a"]);
});

test("nothing follows the request that holds the project up", () => {
  const a = chatOf("a", 0);
  const items = [a.asks("Clean up"), a.says("Looking"), a.runs(), a.says("Which one?"), a.item("question", { status: "pending", blocks: true })];
  expect(kinds(show([running(a)], items))).toEqual(["time", "bubble", "said", "said", "ask"]);
  expect(show([running(a)], items).at(-1)?.gap).toBe(6);
});

test("a request that comes after the turn ended goes below everything", () => {
  const [a, b] = [chatOf("a", 0), chatOf("b", 50 * MINUTE)];
  const ended = [a.asks("Make it fast"), a.sends("cache"), a.runs(), a.says("Started.")];
  const [soon, late, next] = [2, 40, 41].map((minutes) => a.wants({ childThreadId: "cache", createdAt: minutes * MINUTE }));
  expect(kinds(show([a.turn], [...ended, soon!]))).toEqual(["time", "bubble", "said", "sent", "ask"]);
  const rows = show([a.turn, b.turn], [...ended, soon!, late!, next!, b.wakes(["cache", "Faster"]), b.says("The cache is done.")]);
  expect(above(rows)).toEqual([["time", 0], ["bubble", 14], ["said", 16], ["sent", 2], ["ask", 16], ["time", 26], ["ask", 14], ["ask", 6], ["time", 26], ["said", 14]]);
  expect(rows.flatMap((row) => (row.kind === "time" ? [row.at] : []))).toEqual([1, 40 * MINUTE, 50 * MINUTE + 2]);
  const stopped = chatOf("c", 0, "cancelled");
  const cut = [stopped.asks("Go"), stopped.runs(), stopped.wants({ childThreadId: "cache", createdAt: 2 * MINUTE })];
  expect(kinds(show([stopped.turn], cut))).toEqual(["time", "bubble", "ended", "ask"]);
});

test("an answer shows in the request alone", () => {
  const [a, b] = [chatOf("a", 0), chatOf("b", 5 * MINUTE)];
  const card = a.wants({ status: "completed" });
  const items = [a.asks("Clean up"), a.says("Which one?"), a.posts(), card, b.answers(card, "The cache"), b.runs(), b.says("Deleted.")];
  expect(kinds(show([a.turn, b.turn], items))).toEqual(["time", "bubble", "said", "ask", "said"]);
  expect(texts(show([a.turn, b.turn], items), items)).toEqual(["Which one?", "Deleted."]);
});

test("questions and cards stay in place between the messages", () => {
  const a = chatOf("a", 0);
  const items = [
    a.asks("Clean up"), a.runs(), a.says("Which one?"), a.item("question"), a.runs(), a.item("proposedPlan"), a.item("htmlRender"),
    a.item("sentMessage", { text: "The draft" }), a.says("note"), a.runs(), a.says("Done."),
  ];
  expect(kinds(show([a.turn], items))).toEqual(["time", "bubble", "said", "ask", "plan", "render", "said", "said"]);
});

test("files saved one after the other share a row until the project speaks", () => {
  const a = chatOf("a", 0);
  const file = (path: string) => a.item("projectFile", { savedFile: { fileId: path, path } });
  const items = [a.asks("Show me"), a.runs(), file("before.html"), a.runs(), a.item("htmlRender", { savedFile: { path: "after.html" } }), a.says("The second one is faster."), file("numbers.csv"), a.says("Done.")];
  const rows = show([a.turn], items);
  expect(kinds(rows)).toEqual(["time", "bubble", "files", "said", "files", "said"]);
  expect(rows.flatMap((row) => row.kind === "files" ? [row.itemIds.length] : [])).toEqual([2, 1]);
});

test("a turn without a word keeps a way to its steps when the user asked for it", () => {
  const a = chatOf("a", 0);
  const items = [a.asks("Start it"), a.runs(), a.sends("cache")];
  expect(kinds(show([a.turn], items))).toEqual(["time", "bubble", "ended", "sent"]);
  const b = chatOf("b", 0);
  expect(kinds(show([b.turn], [b.wakes(["cache", "Faster"]), b.runs(), b.sends("scroll")]))).toEqual(["time", "sent"]);
});

test("compacting shows as a rule, with nothing else", () => {
  const a = chatOf("a", 0);
  const command = a.asks("/compact");
  expect(kinds(show([running(a)], [command]))).toEqual(["time", "compacting"]);
  const rows = show([a.turn], [command, a.compacts()]);
  expect(kinds(show([a.turn], [command, a.compacts(), a.wants({ childThreadId: "cache" })]))).toEqual(["time", "rule", "ask"]);
  expect(kinds(rows)).toEqual(["time", "rule"]);
  expect(rows[1]?.key).toBe(`bubble:${command.itemId}`);
});

test("a change in one turn leaves the rows of the others untouched", () => {
  const chats = [chatOf("a", 0), chatOf("b", 5 * MINUTE), chatOf("c", 10 * MINUTE)] as const;
  const items = chats.flatMap((chat) => [chat.asks("Go"), chat.says("Looking"), chat.runs(), chat.says("Done")]);
  const turns = [chats[0].turn, chats[1].turn, running(chats[2])];
  const project = createLeadProjector();
  const rows = show(turns, items, [], project);
  const next = show(turns, [...items, chats[2].runs("running")], [], project);
  const firstChanged = next.findIndex((row, index) => row !== rows[index]);
  expect(next[firstChanged]?.kind).toBe("status");
  const open = show(turns, items, ["turn:a"], project);
  expect(kinds(open).filter((kind) => kind === "step").length).toBe(1);
  expect(kinds(show(turns, items, [], project))).toEqual(kinds(rows));
});

test("a saved goal is a line of its own where it was said, while and after the turn runs", () => {
  const a = chatOf("goal", 0);
  const saved = a.item("generic", { tool: "project_goal_saved", target: "Start in one second" });
  const items = [a.asks("The goal is one second"), a.item("generic", { tool: "mcp__s1code__project_goal" }), saved, a.says("Noted.")];
  expect(kinds(show([a.turn], items))).toEqual(["time", "bubble", "goal", "said"]);
  expect(kinds(show([{ ...a.turn, endedAt: null } as TurnView], items)).slice(0, 3)).toEqual(["time", "bubble", "goal"]);
});
