import { expect, test } from "nsh/test";
import type { ItemView, TurnView } from "../../store/types";
import { buildRows, createRowProjector, queuedRows, runsCompactCommand, speaker, type Row } from "./rows";
import { activeAnchor, anchorsOf, markOf, messageAt, railMarks } from "./NavRail";

test("updating the live turn retains settled rows and recomputes their boundary gaps only when needed", () => {
  const items = new Map<string, ItemView>();
  const turns = Array.from({ length: 100 }, (_, index) => {
    const turnId = String(index);
    const user = { turnId, kind: "userMsg", itemId: "u" + index, text: "Question" } as ItemView;
    const reply = { turnId, kind: "agentMsg", itemId: "a" + index, text: "Response", status: "completed" } as ItemView;
    items.set(user.itemId, user);
    items.set(reply.itemId, reply);
    return { turnId, startedAt: 0, endedAt: 10 } as TurnView;
  });
  const input = { ids: [...items.keys()], item: (id: string) => items.get(id), turns, isToggled: () => false };
  const project = createRowProjector();
  const original = project(input);
  const last = { itemId: "u100", turnId: "100", kind: "userMsg", text: "More" } as ItemView;
  items.set(last.itemId, last);
  const next = { ...input, ids: [...input.ids, last.itemId], appendedTo: input.ids };
  const extended = project(next);
  expect(extended).toEqual(buildRows(next));
  expect(extended[0] === original[0]).toBe(true);
  expect(extended[199] === original[199]).toBe(true);
  expect(extended.at(-1)?.gap).toBe(4);
  const changed = { ...next, turns: turns.map(turn => turn.turnId === "98" ? { ...turn, stopReason: "cancelled" as const } : turn) };
  const refreshed = project(changed);
  expect(refreshed).toEqual(buildRows(changed));
  expect(refreshed[0] === original[0]).toBe(true);
});

test("a reused turn honors prepends, disclosure state, changed child status and late resets", () => {
  const project = createRowProjector();
  const items = new Map<string, ItemView>();
  const add = (kind: ItemView["kind"], itemId: string, turnId: string) => {
    items.set(itemId, { kind, itemId, turnId, status: "completed" } as ItemView);
    return itemId;
  };
  const ids = [add("userMsg", "prompt", "t"), add("delegation", "child", "t"), add("execCommand", "tool", "t"), add("agentMsg", "answer", "t")];
  let active = true;
  const toggles = new Set<string>();
  const turns = [{ turnId: "t", startedAt: 0, endedAt: 100 } as TurnView];
  const run = (rows: string[]) => {
    const input = {
      ids: rows, turns, item: (id: string) => items.get(id),
      isToggled: (key: string) => toggles.has(key), delegationActive: () => active,
    };
    const result = project(input);
    expect(result).toEqual(buildRows(input));
    return result;
  };
  expect(run(ids).map(row => row.kind)).toEqual(["bubble", "worked", "delegation", "text"]);
  const earlier = [add("agentMsg", "earlier", "before"), ...ids];
  expect(run(earlier)[1]?.gap).toBe(32);
  active = false;
  expect(run(earlier).map(row => row.kind)).toEqual(["text", "bubble", "worked", "text"]);
  toggles.add("turn:t");
  expect(run(earlier).map(row => row.kind)).toEqual(["text", "bubble", "worked", "delegation", "step", "text"]);
  toggles.clear();
  const reset = add("contextReset", "reset", "context");
  items.set(reset, { ...items.get(reset), resetReason: "userRequested" } as ItemView);
  expect(run([...earlier, reset]).at(-1)?.kind).toBe("text");
  expect(run([...earlier, reset, add("userMsg", "next", "next")]).at(-2)?.kind).toBe("rule");
});

test("navigation preserves unchanged targets and rebinds the active reply and shifted indices", () => {
  const rows: Row[] = [
    { kind: "bubble", key: "a", itemId: "a", gap: 0 },
    { kind: "text", key: "b", itemId: "b", gap: 4 },
    { kind: "bubble", key: "c", itemId: "c", gap: 4 },
  ];
  const first = anchorsOf(rows, speaker);
  const update = anchorsOf([...rows, { kind: "thinking", key: "progress", gap: 4 }], speaker, first);
  expect(first === update).toBe(true);
  const next = anchorsOf([...rows, { kind: "text", key: "d", itemId: "d", gap: 4 }], speaker, update);
  expect(first[0] === next[0]).toBe(true);
  expect(first[1]?.replyId).toBe(null);
  expect(next[1]?.replyId).toBe("d");
  const older = anchorsOf([{ kind: "rule", key: "start", itemId: "start", gap: 0 }, ...rows], speaker, next);
  expect(older[0]?.index).toBe(1);
});

test("navigation marks the newest prompt on screen and otherwise keeps the one being read", () => {
  const anchors = [2, 5, 8, 14].map((index) => ({ index, itemId: String(index), replyId: null }));
  expect(activeAnchor([], 0, 1, false)).toBe(0);
  expect(activeAnchor(anchors, 0, 1, false)).toBe(0);
  expect(activeAnchor(anchors, 4, 10, false)).toBe(2);
  expect(activeAnchor(anchors, 4, 8, false)).toBe(1);
  expect(activeAnchor(anchors, 4, 8, true)).toBe(2);
  expect(activeAnchor(anchors, 8, 8, false)).toBe(2);
  expect(activeAnchor(anchors, 10, 13, false)).toBe(2);
  expect(activeAnchor(anchors, 18, 20, true)).toBe(3);
});

test("the navigation rail keeps every loaded message reachable when it runs out of room", () => {
  expect(railMarks(4, 400)).toEqual({ height: 27, marks: 4 });
  const packed = railMarks(200, 300);
  expect(packed).toEqual({ height: 300, marks: 61 });
  expect(markOf(3, 4, 4)).toBe(3);
  expect(markOf(0, 200, packed.marks)).toBe(0);
  expect(markOf(199, 200, packed.marks)).toBe(60);
  const marks = Array.from({ length: 200 }, (_, index) => markOf(index, 200, packed.marks));
  expect(new Set(marks).size).toBe(61);
  expect(messageAt(-5, 300, 200)).toBe(0);
  expect(messageAt(150, 300, 200)).toBe(100);
  expect(messageAt(900, 300, 200)).toBe(199);
});

test("a local bubble keeps its row when the host assigns an item and turn", () => {
  const row = (itemId: string) => buildRows({
    ids: [itemId],
    item: () => ({ itemId, turnId: itemId, kind: "userMsg", clientMsgId: "cm_a" } as ItemView),
    turns: [],
    isToggled: () => false,
  })[0];
  expect(row("local/cm_a")?.key).toBe("bubble:cm_a");
  expect(row("itm_real")?.key).toBe("bubble:cm_a");
});

test("queued messages follow the conversation in order and stay together", () => {
  const queued = ["first", "second"].map((itemId) => ({ itemId }) as ItemView);
  expect(queuedRows(queued, true).map((row) => [row.key, row.gap])).toEqual([["queued:first", 24], ["queued:second", 8]]);
  expect(queuedRows(queued, false)[0]?.gap).toBe(8);
  expect(queuedRows([], true)).toEqual([]);
});

test("a direct answer has no empty disclosure", () => {
  const answer = { itemId: "answer", turnId: "turn", kind: "agentMsg" } as ItemView;
  const rows = buildRows({
    ids: [answer.itemId],
    item: () => answer,
    turns: [{ turnId: "turn", startedAt: 0, endedAt: 100 } as TurnView],
    isToggled: () => false,
  });
  expect(rows.map((row) => row.kind)).toEqual(["text"]);
});

test("a todo list update after the answer keeps the answer out of the fold", () => {
  const items = ["userMsg", "execCommand", "agentMsg", "plan"].map((kind, index) => ({
    itemId: String(index), turnId: "turn", kind, status: "completed",
  } as ItemView));
  const rows = buildRows({
    ids: items.map((item) => item.itemId),
    item: (id) => items[Number(id)],
    turns: [{ turnId: "turn", startedAt: 0, endedAt: 100 } as TurnView],
    isToggled: () => false,
  });
  expect(rows.map((row) => [row.kind, "itemId" in row ? row.itemId : undefined])).toEqual([["bubble", "0"], ["worked", undefined], ["text", "2"]]);
});

test("prose separates mixed segments and failure stays in its segment", () => {
  const items = ["completed", "completed", "failed"].map((status, index) => ({
    itemId: String(index), turnId: "turn", kind: "execCommand", status,
  } as ItemView));
  items.push({ itemId: "3", turnId: "turn", kind: "agentMsg" } as ItemView, { itemId: "4", turnId: "turn", kind: "readSearch" } as ItemView);
  const rows = buildRows({
    ids: items.map((item) => item.itemId),
    item: (id) => items[Number(id)],
    turns: [],
    isToggled: () => false,
  });
  expect(rows.map((row) => row.kind)).toEqual(["explored", "text", "step"]);
});

test("an open turn with one segment lists its steps without a second disclosure", () => {
  const items = ["completed", "failed"].map((status, index) => ({
    itemId: String(index), turnId: "turn", kind: "execCommand", status,
  } as ItemView));
  items.push({ itemId: "2", turnId: "turn", kind: "agentMsg" } as ItemView);
  const rows = buildRows({
    ids: items.map((item) => item.itemId),
    item: (id) => items[Number(id)],
    turns: [{ turnId: "turn", startedAt: 0, endedAt: 100 } as TurnView],
    isToggled: (key) => key === "turn:turn",
  });
  expect(rows.map((row) => row.kind)).toEqual(["worked", "step", "step", "text"]);
});

test("one tool between thoughts keeps three individual disclosures in chronological order", () => {
  const items = ["thought", "execCommand", "thought"].map((kind, index) => ({
    itemId: String(index), turnId: "turn", kind, status: "completed",
  } as ItemView));
  const input = {
    ids: items.map(item => item.itemId), item: (id: string) => items[Number(id)], isToggled: () => false,
  };
  expect(buildRows({ ...input, turns: [] }).map(row => row.key)).toEqual(["item:0", "item:1", "item:2"]);
  const live = buildRows({
    ...input, turns: [{ turnId: "turn", startedAt: 5 } as TurnView],
    item: id => id === "1" ? { ...input.item(id), status: "running" } as ItemView : input.item(id),
  });
  expect(live.flatMap(row => row.kind === "step" && row.tail ? [row.itemId] : [])).toEqual(["1"]);
});

test("only the latest active step in an open group carries the live treatment", () => {
  const items = ["running", "running", "completed"].map((status, index) => ({
    itemId: String(index), turnId: "turn", kind: "execCommand", status,
  } as ItemView));
  const rows = buildRows({
    ids: items.map(item => item.itemId), item: id => items[Number(id)],
    turns: [{ turnId: "turn", startedAt: 5 } as TurnView], isToggled: () => true,
  });
  expect(rows.filter(row => row.kind === "step" && row.tail).map(row => row.key)).toEqual(["item:1"]);
  expect(rows[1]).toMatchObject({ kind: "explored", key: "activity:turn", open: true });
});

test("the restart marker precedes the reply even when work is folded", () => {
  const items = [
    { itemId: "restart", turnId: "t", kind: "system", systemCode: "restartContinuation", status: "completed" },
    { itemId: "answer", turnId: "t", kind: "agentMsg", status: "completed" },
  ] as ItemView[];
  const rows = buildRows({
    ids: items.map((item) => item.itemId),
    item: (id) => items.find((item) => item.itemId === id),
    turns: [{ turnId: "t", startedAt: 0, endedAt: 100 } as TurnView],
    isToggled: () => false,
  });
  expect(rows.map((row) => row.key)).toEqual(["step:restart", "text:answer"]);
});

test("an interrupted turn keeps its outcome visible exactly once", () => {
  const items = [
    { itemId: "call", turnId: "t", kind: "execCommand", status: "cancelled" },
    { itemId: "outcome", turnId: "t", kind: "system", systemCode: "interrupted", status: "completed" },
  ] as ItemView[];
  for (const open of [false, true]) {
    const rows = buildRows({
      ids: items.map((item) => item.itemId),
      item: (id) => items.find((item) => item.itemId === id),
      turns: [{ turnId: "t", endedAt: 1, startedAt: 0 } as TurnView],
      isToggled: () => open,
    });
    expect(rows.filter((row) => row.kind === "step" && row.itemId === "outcome").length).toBe(1);
  }
});

test("worked folds finished subagents and keeps running ones visible", () => {
  const items = ["agentMsg", "execCommand", "delegation", "delegation", "agentMsg"].map((kind, i) =>
    ({ itemId: String(i), turnId: "turn", kind, status: i === 3 ? "running" : "completed" } as ItemView));
  const input = {
    ids: items.map((item) => item.itemId), item: (id: string) => items[Number(id)],
    turns: [{ turnId: "turn", startedAt: 0, endedAt: 100 } as TurnView],
  };
  expect(buildRows({ ...input, isToggled: () => false }).map((row) => row.kind === "delegation" ? row.itemId : row.kind))
    .toEqual(["worked", "3", "text"]);
  expect(buildRows({ ...input, isToggled: () => false, delegationActive: () => false }).map((row) => row.kind))
    .toEqual(["worked", "text"]);
});

test("standalone context markers collapse to the last one preceding new activity", () => {
  const items = [
    { itemId: "first", turnId: "switch1", kind: "contextReset", resetReason: "userRequested" },
    { itemId: "second", turnId: "switch2", kind: "contextReset", resetReason: "userRequested" },
    { itemId: "message", turnId: "turn", kind: "userMsg" },
    { itemId: "unused", turnId: "switch3", kind: "contextReset", resetReason: "userRequested" },
  ] as ItemView[];
  const rows = buildRows({
    ids: items.map((item) => item.itemId),
    item: (id) => items.find((item) => item.itemId === id),
    turns: [], isToggled: () => false,
  });
  expect(rows.map((row) => row.key)).toEqual(["rule:second", "bubble:message"]);
});

test("consecutive delegations can fold together without hiding singleton delegates or crossing prose", () => {
  const kinds = ["readSearch", "delegation", "delegation", "agentMsg", "delegation", "agentMsg"];
  const items = kinds.map((kind, i) => ({ itemId: String(i), turnId: "turn", kind, status: "running" } as ItemView));
  const input = {
    ids: items.map((item) => item.itemId), item: (id: string) => items[Number(id)],
    turns: [{ turnId: "turn", startedAt: 0, endedAt: 100 } as TurnView],
  };
  for (const worked of [false, true]) {
    for (const folded of [false, true]) {
      const rows = buildRows({
        ...input, isToggled: (key) => key === "turn:turn" ? worked : folded,
      });
      const groups = rows.filter((row) => row.kind === "delegates");
      expect(groups.map((row) => [row.key, row.itemIds, row.open])).toEqual([["delegates:1", ["1", "2"], !folded]]);
      expect(rows.filter((row) => row.kind === "delegation").map((row) => row.itemId)).toEqual(folded ? ["4"] : ["1", "2", "4"]);
      expect(rows.filter((row) => row.kind === "step").length).toBe(worked ? 1 : 0);
    }
  }
});

test("a running native delegated tool alone needs no turn disclosure and folds once it finishes", () => {
  const native = { itemId: "agent", turnId: "turn", kind: "generic", action: "delegate", status: "running" } as ItemView;
  const input = {
    ids: [native.itemId],
    turns: [{ turnId: "turn", startedAt: 0, endedAt: 100 } as TurnView],
    isToggled: () => false,
  };
  expect(buildRows({ ...input, item: () => native }).map((row) => row.kind)).toEqual(["delegation"]);
  expect(buildRows({ ...input, item: () => ({ ...native, status: "completed" }) }).map((row) => row.kind)).toEqual(["worked"]);
});

test("turns, speakers, related actions and answer controls have distinct spacing", () => {
  const kinds = ["userMsg", "execCommand", "execCommand", "delegation", "delegation", "agentMsg", "userMsg", "agentMsg"];
  const items = kinds.map((kind, index) => ({
    itemId: String(index), turnId: index < 6 ? "one" : "two", kind, status: "completed",
  } as ItemView));
  const input = {
    ids: items.map((item) => item.itemId), item: (id: string) => items[Number(id)],
    turns: ["one", "two"].map((turnId) => ({ turnId, startedAt: 0, endedAt: 100 } as TurnView)),
    delegationActive: () => true,
  };
  const gaps = (open: boolean) => buildRows({ ...input, isToggled: (key) => key === "turn:one" && open }).map((row) => [row.kind, row.gap]);
  expect(gaps(true)).toEqual([
    ["bubble", 0], ["worked", 0], ["explored", 4], ["delegates", 8],
    ["delegation", 0], ["delegation", 0], ["text", 16],
    ["bubble", 4], ["text", 0],
  ]);
  expect(gaps(false)).toEqual([
    ["bubble", 0], ["worked", 0], ["delegates", 8], ["delegation", 0], ["delegation", 0], ["text", 16],
    ["bubble", 4], ["text", 0],
  ]);
});

test("answer controls close the turn and their height comes out of the next turn gap", () => {
  const items = [
    { itemId: "0", turnId: "one", kind: "userMsg", status: "completed" },
    { itemId: "1", turnId: "one", kind: "editDiff", status: "completed", path: "a.txt", added: 1, removed: 0 },
    { itemId: "2", turnId: "one", kind: "agentMsg", status: "completed" },
    { itemId: "3", turnId: "two", kind: "userMsg", status: "completed" },
    { itemId: "4", turnId: "two", kind: "execCommand", status: "cancelled" },
    { itemId: "5", turnId: "three", kind: "userMsg", status: "completed" },
  ] as ItemView[];
  const rows = buildRows({
    ids: items.map((item) => item.itemId), item: (id: string) => items[Number(id)],
    turns: ["one", "two", "three"].map((turnId) => ({ turnId, startedAt: 0, endedAt: 100 } as TurnView)),
    isToggled: () => false,
  });
  expect(rows.map((row) => [row.kind, row.gap, "footer" in row && row.footer !== undefined])).toEqual([
    ["bubble", 0, false], ["worked", 0, false], ["text", 16, true],
    ["bubble", 4, false], ["worked", 0, false],
    ["bubble", 32, false],
  ]);
});


test("a turn with only delegations has a single disclosure", () => {
  const items = ["a", "b"].map((itemId) => ({ itemId, turnId: "turn", kind: "delegation" } as ItemView));
  const rows = buildRows({
    ids: items.map((item) => item.itemId), item: (id) => items.find((item) => item.itemId === id),
    turns: [{ turnId: "turn", startedAt: 0, endedAt: 100 } as TurnView], isToggled: () => false, delegationActive: () => true,
  });
  expect(rows.map((row) => row.kind)).toEqual(["delegates", "delegation", "delegation"]);
});

test("a provider failure stays visible when a plan settles after it", () => {
  const items = [
    { itemId: "failure", turnId: "turn", kind: "system", systemCode: "agentError" },
    { itemId: "plan", turnId: "turn", kind: "plan" },
  ] as ItemView[];
  const rows = buildRows({
    ids: items.map((item) => item.itemId),
    item: (id) => items.find((item) => item.itemId === id),
    turns: [{ turnId: "turn", endedAt: 1, startedAt: 0 } as TurnView],
    isToggled: () => false,
  });
  expect(rows.map((row) => row.key)).toEqual(["turn:turn", "step:failure"]);
});

test("a running turn opens with the working row, folds thoughts and tools between prose, and keeps its last line alive", () => {
  const kinds = ["userMsg", "thought", "readSearch", "thought", "execCommand", "agentMsg", "thought", "editDiff"];
  const build = (last: string, isToggled: (key: string) => boolean = () => false) => {
    const items = kinds.map((kind, index) => ({
      itemId: String(index), turnId: "turn", kind, status: index === 7 ? last : "completed",
    } as ItemView));
    return buildRows({
      ids: items.map((item) => item.itemId), item: (id: string) => items[Number(id)],
      turns: [{ turnId: "turn", startedAt: 5 } as TurnView], isToggled,
    });
  };
  const folded = build("running");
  expect(folded.map((row) => row.kind)).toEqual(["bubble", "working", "explored", "text", "step", "step"]);
  expect(folded.map((row) => row.gap)).toEqual([0, 0, 4, 8, 6, 2]);
  expect(folded[1]).toEqual({ kind: "working", key: "turn:turn", gap: 0, startedAt: 5 });
  expect(folded.flatMap((row) => (row.kind === "explored" ? [[row.itemIds, row.tail === true]] : [])))
    .toEqual([[["1", "2", "3", "4"], false]]);
  expect(build("completed").at(-1)).toMatchObject({ kind: "step", itemId: "7", tail: true });
  expect(build("failed").map((row) => row.kind).slice(-2)).toEqual(["step", "thinking"]);
  const opened = build("completed", (key) => key === "explore:6");
  expect(opened.map((row) => (row.kind === "step" ? `${row.itemId}${row.tail ? "*" : ""}` : row.kind)))
    .toEqual(["bubble", "working", "explored", "text", "6", "7*"]);
  expect(opened[5]).toMatchObject({ key: folded[5]?.key });
});

test("thinking, a single step and a growing group share one live row without losing the disclosure key", () => {
  const items = [
    { itemId: "0", turnId: "t", kind: "userMsg", status: "completed" },
    { itemId: "1", turnId: "t", kind: "readSearch", status: "running" },
    { itemId: "2", turnId: "t", kind: "execCommand", status: "failed" },
    { itemId: "3", turnId: "t", kind: "agentMsg", status: "completed" },
  ] as ItemView[];
  const rows = (length: number) => buildRows({
    ids: items.slice(0, length).map(item => item.itemId), item: id => items[Number(id)],
    turns: [{ turnId: "t", startedAt: 0 } as TurnView], isToggled: key => key === "explore:1",
  });
  const key = rows(1).at(-1)?.key;
  expect(rows(2).at(-1)).toMatchObject({ kind: "step", key, gap: 4 });
  expect(rows(3).map(row => row.kind)).toEqual(["bubble", "working", "explored", "step", "step"]);
  expect(rows(3)[2]).toMatchObject({ key, open: true });
  expect(rows(3)[3]).toMatchObject({ itemId: "1", tail: true });
  expect(rows(4)[2]).toMatchObject({ open: true, key: "explore:1" });
  expect(rows(4).at(-1)).toMatchObject({ kind: "thinking", key, gap: 6 });
});

test("a running turn shows thinking only when its last row shows no progress of its own", () => {
  const rowsOf = (kinds: string[], status = "running", endedAt?: number) => {
    const items = kinds.map((kind, index) => ({
      itemId: String(index), turnId: "turn", kind, status: index === kinds.length - 1 ? status : "completed",
    } as ItemView));
    return buildRows({
      ids: items.map((item) => item.itemId), item: (id) => items[Number(id)],
      turns: [{ turnId: "turn", startedAt: 0, endedAt } as TurnView], isToggled: () => false,
    }).map((row) => row.kind);
  };
  expect(rowsOf([])).toEqual([]);
  expect(rowsOf(["userMsg"], "completed")).toEqual(["bubble", "working", "thinking"]);
  expect(rowsOf(["userMsg", "agentMsg"])).toEqual(["bubble", "working", "text"]);
  expect(rowsOf(["userMsg", "agentMsg"], "completed")).toEqual(["bubble", "working", "text", "thinking"]);
  expect(rowsOf(["userMsg", "execCommand"])).toEqual(["bubble", "working", "step"]);
  expect(rowsOf(["userMsg", "execCommand"], "completed")).toEqual(["bubble", "working", "step"]);
  expect(rowsOf(["userMsg", "execCommand"], "cancelled")).toEqual(["bubble", "working", "step", "thinking"]);
  expect(rowsOf(["userMsg", "execCommand", "plan"])).toEqual(["bubble", "working", "step", "step", "thinking"]);
  expect(rowsOf(["userMsg", "question"])).toEqual(["bubble", "working", "step"]);
  expect(rowsOf(["userMsg", "agentMsg"], "completed", 10)).toEqual(["bubble", "text"]);
});

test("progress updates stay close together while a final answer starts a new paragraph", () => {
  const items = ["execCommand", "agentMsg", "agentMsg", "agentMsg"].map((kind, index) => ({
    itemId: String(index), turnId: "t", kind, status: "completed",
  } as ItemView));
  const rows = buildRows({
    ids: items.map(item => item.itemId), item: id => items[Number(id)],
    turns: [{ turnId: "t", startedAt: 0, endedAt: 100 } as TurnView], isToggled: () => true,
  });
  expect(rows.filter(row => row.kind === "text").map(row => row.gap)).toEqual([8, 8, 16]);
});

test("an opened turn keeps the segments it showed while running, and a turn that is one segment lists its steps", () => {
  const rowsOf = (kinds: string[]) => {
    const items = kinds.map((kind, index) => ({ itemId: String(index), turnId: "turn", kind, status: "completed" } as ItemView));
    const input = {
      ids: items.map((item) => item.itemId), item: (id: string) => items[Number(id)],
      turns: [{ turnId: "turn", startedAt: 0, endedAt: 100 } as TurnView],
    };
    return (open: string[]) => buildRows({ ...input, isToggled: (key) => open.includes(key) })
      .map((row) => (row.kind === "step" ? row.itemId : row.kind));
  };
  const mixed = rowsOf(["thought", "readSearch", "agentMsg", "editDiff", "execCommand", "thought", "agentMsg"]);
  expect(mixed([])).toEqual(["worked", "text"]);
  expect(mixed(["turn:turn"])).toEqual(["worked", "0", "1", "text", "explored", "text"]);
  expect(mixed(["turn:turn", "explore:3"])).toEqual(["worked", "0", "1", "text", "explored", "3", "4", "5", "text"]);
  expect(rowsOf(["thought", "readSearch", "execCommand", "agentMsg"])(["turn:turn"])).toEqual(["worked", "0", "1", "2", "text"]);
});

test("a message sent to the user stays out of the folded work and above the final reply", () => {
  const items = [
    { itemId: "read", turnId: "turn", kind: "readSearch", status: "completed" },
    { itemId: "draft", turnId: "turn", kind: "sentMessage", status: "completed" },
    { itemId: "note", turnId: "turn", kind: "agentMsg", status: "completed" },
    { itemId: "run", turnId: "turn", kind: "execCommand", status: "completed" },
    { itemId: "answer", turnId: "turn", kind: "agentMsg", status: "completed" },
  ] as ItemView[];
  const input = (endedAt: number | null) => ({
    ids: items.map((item) => item.itemId),
    item: (id: string) => items.find((item) => item.itemId === id),
    turns: [{ turnId: "turn", startedAt: 0, endedAt } as TurnView],
    isToggled: () => false,
  });
  expect(buildRows(input(100)).map((row) => [row.kind, "itemId" in row ? row.itemId : null])).toEqual([
    ["worked", null], ["text", "draft"], ["text", "answer"],
  ]);
  const live = buildRows(input(null)).map((row) => [row.kind, "itemId" in row ? row.itemId : null]);
  expect(live.slice(0, 3)).toEqual([["working", null], ["step", "read"], ["text", "draft"]]);
});

test("a rendered page stays out of the folded work and sits above the final reply", () => {
  const items = [
    { itemId: "read", turnId: "turn", kind: "readSearch", status: "completed" },
    { itemId: "page", turnId: "turn", kind: "htmlRender", status: "completed" },
    { itemId: "run", turnId: "turn", kind: "execCommand", status: "completed" },
    { itemId: "answer", turnId: "turn", kind: "agentMsg", status: "completed" },
  ] as ItemView[];
  const input = (endedAt: number | null) => ({
    ids: items.map((item) => item.itemId),
    item: (id: string) => items.find((item) => item.itemId === id),
    turns: [{ turnId: "turn", startedAt: 0, endedAt } as TurnView],
    isToggled: () => false,
  });
  expect(buildRows(input(100)).map((row) => [row.kind, "itemId" in row ? row.itemId : null])).toEqual([
    ["worked", null], ["render", "page"], ["text", "answer"],
  ]);
  const live = buildRows(input(null)).map((row) => row.kind);
  expect(live.slice(0, 3)).toEqual(["working", "step", "render"]);
});

const outline = (rows: ReturnType<typeof buildRows>) => rows.map(row => "itemId" in row ? row.itemId : row.kind);

function turnOf(items: Partial<ItemView>[], turn: Partial<TurnView> = {}) {
  const views = items.map((item, index) => ({ itemId: String(index), turnId: "t", createdAt: index * 100, status: "completed", ...item } as ItemView));
  return (endedAt: number | null, open: string[] = []) => buildRows({
    ids: views.map(item => item.itemId), item: id => views[Number(id)],
    turns: [{ turnId: "t", startedAt: 0, endedAt, ...turn } as TurnView], isToggled: key => open.includes(key),
  });
}

const compacted = { kind: "generic", tool: "context_compaction", text: "" } as const;

test("a steered turn keeps one header while it runs and folds as one when it ends", () => {
  const rows = turnOf(["userMsg", "execCommand", "agentMsg", "userMsg", "userMsg", "readSearch", "agentMsg"].map(kind => ({ kind } as ItemView)));
  const live = rows(null), folded = rows(800), opened = rows(800, ["turn:t"]);
  expect(outline(live)).toEqual(["0", "working", "1", "2", "3", "4", "5", "6", "thinking"]);
  expect(live[1]).toMatchObject({ key: "turn:t", startedAt: 0 });
  expect(outline(folded)).toEqual(["0", "worked", "2", "3", "4", "6"]);
  expect(folded[1]).toMatchObject({ key: "turn:t", durationMs: 800, itemIds: ["1", "5"] });
  expect(outline(opened)).toEqual(["0", "worked", "1", "2", "3", "4", "5", "6"]);
  expect(folded.flatMap(row => "footer" in row && row.footer ? [row.itemId] : [])).toEqual(["6"]);
  for (const list of [live, folded, opened]) expect(new Set(list.map(row => row.key)).size).toBe(list.length);
});

test("a note the agent kept working after folds with the turn even when a steer follows", () => {
  const rows = turnOf(["userMsg", "agentMsg", "execCommand", "userMsg", "readSearch", "execCommand", "agentMsg"].map(kind => ({ kind } as ItemView)));
  expect(outline(rows(800))).toEqual(["0", "worked", "3", "6"]);
  expect(outline(rows(800, ["turn:t"]))).toEqual(["0", "worked", "1", "2", "3", "explored", "6"]);
});

test("stopping a steered turn folds all of it and keeps the last words", () => {
  const rows = turnOf(["userMsg", "agentMsg", "execCommand", "userMsg", "execCommand"].map(kind => ({ kind } as ItemView)), { stopReason: "cancelled" });
  expect(outline(rows(800))).toEqual(["0", "worked", "1", "3"]);
  expect(rows(800)[1]).toMatchObject({ key: "turn:t", stopped: true, durationMs: 800, itemIds: ["2", "4"] });
});

test("a steer is set apart from the steps around it", () => {
  const rows = turnOf(["userMsg", "execCommand", "userMsg", "execCommand"].map(kind => ({ kind } as ItemView)));
  expect(rows(null).map(row => [row.kind, row.gap])).toEqual([["bubble", 0], ["working", 0], ["step", 4], ["bubble", 16], ["step", 0]]);
});

test("settling or folding a turn never relocates a caption, page, image, or sent message", () => {
  const kinds = ["userMsg", "readSearch", "agentMsg", "htmlRender", "sentMessage", "agentMsg", "generic", "proposedPlan", "agentMsg"];
  const items = kinds.map((kind, i) => ({ kind, itemId: String(i), turnId: "t", status: "completed", viewedImage: i === 6 ? "sun.png" : null } as ItemView));
  for (const endedAt of [null, 100]) for (const open of [false, true]) {
    const rows = buildRows({
      ids: items.map(i => i.itemId), item: id => items[Number(id)],
      turns: [{ turnId: "t", startedAt: 0, endedAt } as TurnView], isToggled: () => open,
    });
    expect(rows.flatMap(row => "itemId" in row && row.itemId !== "1" ? [row.itemId] : [])).toEqual(["0", "2", "3", "4", "5", "6", "7", "8"]);
  }
});

test("a compact command and its receipt occupy one position even after folding", () => {
  const items = [
    { itemId: "0", kind: "userMsg", text: "/compact", turnId: "t" } as ItemView,
    { itemId: "1", kind: "generic", tool: "context_compaction", text: "", turnId: "t", status: "completed" } as ItemView,
  ];
  for (const endedAt of [null, 100]) {
    const rows = buildRows({
      ids: ["0", "1"], item: id => items[Number(id)],
      turns: [{ turnId: "t", startedAt: 0, endedAt } as TurnView], isToggled: () => false,
    });
    expect(rows.map(row => "itemId" in row ? row.itemId : row.kind)).toEqual(["1"]);
    expect(rows.map(row => [row.kind, row.key])).toEqual([["rule", "bubble:0"]]);
  }
  const running = { ...items[1], status: "running" } as ItemView;
  const live = buildRows({
    ids: ["0", "1"], item: id => (id === "1" ? running : items[0]),
    turns: [{ turnId: "t", startedAt: 0, endedAt: null } as TurnView], isToggled: () => false,
  });
  expect(live.map(row => [row.kind, row.key])).toEqual([["compacting", "bubble:0"]]);
  const failed = { ...items[1], status: "failed" } as ItemView;
  const ended = buildRows({
    ids: ["0", "1"], item: id => (id === "1" ? failed : items[0]),
    turns: [{ turnId: "t", startedAt: 0, endedAt: 100 } as TurnView], isToggled: () => false,
  });
  expect(ended.map(row => [row.kind, row.key])).toEqual([["step", "bubble:0"]]);
});

test("a compaction the agent starts on its own shows its progress inside the turn", () => {
  const items = [
    { itemId: "0", kind: "userMsg", text: "Fix the parser", turnId: "t" } as ItemView,
    { itemId: "1", kind: "generic", tool: "context_compaction", text: "", turnId: "t", status: "running" } as ItemView,
  ];
  const rows = buildRows({
    ids: ["0", "1"], item: id => items[Number(id)],
    turns: [{ turnId: "t", startedAt: 0, endedAt: null } as TurnView], isToggled: () => false,
  });
  expect(rows.map(row => row.kind)).toEqual(["bubble", "working", "step"]);
  expect(rows.at(-1)).toMatchObject({ key: "activity:t", itemId: "1", tail: true });
});

test("a compaction after other steps carries the live treatment until it ends", () => {
  const rows = (status: ItemView["status"]) => turnOf([{ kind: "userMsg", text: "Fix the parser" }, { kind: "execCommand" }, { kind: "readSearch" }, { ...compacted, status }])(null);
  const live = (list: ReturnType<typeof rows>) => list.flatMap(row => "tail" in row && row.tail ? [row.kind] : []);
  expect(rows("running").map(row => row.kind)).toEqual(["bubble", "working", "explored", "step"]);
  expect(live(rows("running"))).toEqual(["step"]);
  expect(rows("completed").map(row => row.kind)).toEqual(["bubble", "working", "explored", "rule", "thinking"]);
  expect(rows("failed").map(row => row.kind)).toEqual(["bubble", "working", "explored", "step", "thinking"]);
  expect(live(rows("failed"))).toEqual([]);
});

test("a compaction the agent starts on its own folds with the turn it happened in", () => {
  const rows = turnOf([{ kind: "userMsg", text: "Fix the parser" }, { kind: "execCommand" }, compacted, { kind: "readSearch" }, { kind: "agentMsg" }]);
  expect(rows(null).map(row => row.kind)).toEqual(["bubble", "working", "step", "rule", "step", "text", "thinking"]);
  expect(outline(rows(800))).toEqual(["0", "worked", "4"]);
  expect(rows(800)[1]).toMatchObject({ key: "turn:t", durationMs: 800, itemIds: ["1", "2", "3"] });
  expect(rows(800, ["turn:t"]).map(row => row.kind)).toEqual(["bubble", "worked", "step", "rule", "step", "text"]);
});

test("a compaction after the final reply does not fold the reply away", () => {
  const rows = turnOf([{ kind: "userMsg", text: "Fix the parser" }, { kind: "execCommand" }, { kind: "agentMsg" }, compacted]);
  expect(outline(rows(800))).toEqual(["0", "worked", "2"]);
  expect(rows(800).at(-1)).toMatchObject({ footer: { itemId: "2", endedAt: 800 } });
  expect(rows(800, ["turn:t"]).map(row => row.kind)).toEqual(["bubble", "worked", "step", "text", "rule"]);
});

test("a request recorded in the turn of a compact command keeps its own header and fold", () => {
  const rows = turnOf([{ kind: "userMsg", text: "/compact" }, compacted, { kind: "userMsg", text: "Fix the parser" }, { kind: "execCommand" }, { kind: "agentMsg" }]);
  expect(rows(null).map(row => row.kind)).toEqual(["rule", "bubble", "working", "step", "text", "thinking"]);
  expect(rows(800).map(row => [row.kind, row.key])).toEqual([["rule", "bubble:0"], ["bubble", "bubble:2"], ["worked", "turn:t"], ["text", "text:4"]]);
});

test("a stopped compact command shows only that it stopped", () => {
  const rows = turnOf([{ kind: "userMsg", text: "/compact" }, { ...compacted, status: "cancelled" }], { stopReason: "cancelled" });
  expect(rows(800).map(row => [row.kind, row.key])).toEqual([["step", "bubble:0"]]);
});

test("only a running compact command keeps later messages out of its turn", () => {
  const runs = (items: Partial<ItemView>[], endedAt: number | null = null) => {
    const views = items.map((item, index) => ({ itemId: String(index), turnId: "t", ...item } as ItemView));
    return runsCompactCommand({ ids: views.map(item => item.itemId), item: id => views[Number(id)], turns: [{ turnId: "t", startedAt: 0, endedAt } as TurnView] });
  };
  const command = { kind: "userMsg", text: "/compact" } as const;
  expect(runs([command])).toBe(true);
  expect(runs([command, compacted, { kind: "userMsg", text: "Not received yet", turnId: "" }])).toBe(true);
  expect(runs([command, compacted], 100)).toBe(false);
  expect(runs([{ ...command, turnId: "earlier" }, { kind: "userMsg", text: "Fix the parser" }, compacted])).toBe(false);
  expect(runs([{ ...command, attachments: [{} as ItemView["attachments"][number]] }])).toBe(false);
});

test("manual compression has one progress line before the provider reports it", () => {
  const command = { kind: "userMsg", itemId: "cmd", turnId: "t", text: " /COMPACT " } as ItemView;
  const input = {
    ids: ["cmd"], item: () => command,
    turns: [{ turnId: "t", startedAt: 1, endedAt: null } as TurnView], isToggled: () => false,
  };
  expect(buildRows(input).map(row => [row.kind, row.key])).toEqual([["compacting", "bubble:cmd"]]);
  const local = { ...command, clientMsgId: "local" } as ItemView;
  expect(buildRows({ ...input, item: () => local, turns: [] }).map(row => row.key)).toEqual(["bubble:local"]);
  expect(buildRows({ ...input, item: () => local }).map(row => row.key)).toEqual(["bubble:local"]);
  expect(buildRows({ ...input, item: () => ({ ...command, text: "/compact the spacing" }) }).map(row => row.kind))
    .toEqual(["bubble", "working", "thinking"]);
});

test("a progress note before a provider error stays in the trace", () => {
  const items = [
    { kind: "agentMsg", text: "Starting the next request.", itemId: "note", turnId: "t" } as ItemView,
    { kind: "system", systemCode: "agentError", itemId: "failure", turnId: "t" } as ItemView,
  ];
  const rows = buildRows({
    ids: ["note", "failure"], item: id => items.find(i => i.itemId === id),
    turns: [{ turnId: "t", startedAt: 0, endedAt: 50 } as TurnView], isToggled: () => false,
  });
  expect(rows.map(row => row.key)).toEqual(["turn:t", "step:failure"]);
});

test("a standalone HTML result keeps its list slot without an empty work summary", () => {
  for (const kinds of [["userMsg", "htmlRender"], ["userMsg", "htmlRender", "agentMsg"]]) {
    const items = kinds.map((kind, i) =>
      ({ kind, itemId: String(i), turnId: "t", status: "completed" } as ItemView));
    const rows = (endedAt: number | null) => buildRows({
      ids: items.map(item => item.itemId), item: id => items[Number(id)],
      turns: [{ turnId: "t", startedAt: 0, endedAt } as TurnView], isToggled: () => false,
    });
    const live = rows(null);
    const done = rows(50);
    expect(live[1]?.kind).toBe("working");
    expect(done[1]).toMatchObject({ kind: "renderGap", gap: 0 });
    expect(done[2]).toMatchObject({ kind: "render", gap: 24 });
    expect(done.map(row => row.key)).toEqual(live.slice(0, -1).map(row => row.key));
  }
});

test("a folded turn keeps each image after the message that preceded it", () => {
  const items = new Map<string, ItemView>();
  const add = (itemId: string, kind: ItemView["kind"], extra: Partial<ItemView> = {}) => {
    items.set(itemId, { kind, itemId, turnId: "t", status: "completed", ...extra } as ItemView);
    return itemId;
  };
  const ids = [
    add("prompt", "userMsg"),
    add("first", "agentMsg"),
    add("shoot", "execCommand"),
    add("look", "readSearch", { viewedImage: "shot.png" }),
    add("second", "agentMsg"),
    add("edit", "editDiff"),
    add("again", "readSearch", { viewedImage: "shot.png" }),
    add("build", "execCommand"),
    add("answer", "agentMsg"),
  ];
  const turns = [{ turnId: "t", startedAt: 0, endedAt: 100 } as TurnView];
  const rows = buildRows({ ids, turns, item: (id: string) => items.get(id), isToggled: () => false });
  const label = (row: (typeof rows)[number]) => {
    if (row.kind === "media") return `media:${row.itemIds.join(",")}`;
    return row.kind === "text" ? `text:${row.itemId}` : row.kind;
  };
  expect(rows.map(label))
    .toEqual(["bubble", "worked", "text:first", "media:look", "text:second", "media:again", "text:answer"]);
});

test("a pending machine request remains actionable after the asking turn folds", () => {
  const items: ItemView[] = [
    { itemId: "intro", kind: "agentMsg", turnId: "a", status: "completed", text: "Which machine?" } as ItemView,
    { itemId: "move", kind: "handoffRequest", turnId: "a", status: "pending" } as ItemView,
    { itemId: "request", kind: "linkRequest", turnId: "a", status: "pending" } as ItemView,
  ];
  const rows = (endedAt: number | null) => buildRows({
    ids: items.map(item => item.itemId), item: id => items.find(item => item.itemId === id),
    turns: [{ turnId: "a", startedAt: 0, endedAt } as TurnView], isToggled: () => false,
  });
  const keys = (end: number | null) => rows(end).filter(row => row.kind === "link" || row.kind === "text" || row.kind === "handoff").map(row => row.key);
  expect(keys(null)).toEqual(["text:intro", "handoff:move", "link:request"]);
  expect(keys(75)).toEqual(keys(null));
});

test("the continuation appears as the same move divider in the queue and timeline, never as a user prompt", () => {
  const origin = { envId: "office", threadId: "original", label: "Office" };
  const item = { itemId: "move", turnId: "resumed", kind: "userMsg", text: "Resume", movedFrom: origin } as ItemView;
  const rows = buildRows({ ids: [item.itemId], item: () => item, turns: [], isToggled: () => false });
  expect(rows.map(row => row.kind)).toEqual(["arrival"]);
  expect(rows[0]?.key).toBe(queuedRows([item], false)[0]?.key);
  expect(anchorsOf(rows, speaker)).toEqual([]);
});
