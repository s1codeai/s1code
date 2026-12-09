import { expect, test } from "nsh/test";
import type { ItemView, TurnView } from "../../store/types";
import { buildRows, fileChanges } from "./rows";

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

test("a denied edit does not contribute to changed files", () => {
  const edit = { itemId: "edit", kind: "editDiff", path: "alpha.txt", status: "cancelled", added: 2, removed: 2 } as ItemView;
  expect(fileChanges([edit])).toEqual([]);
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
    ["bubble", 0], ["worked", 24], ["step", 8], ["step", 4], ["delegates", 8],
    ["delegation", 0], ["delegation", 0], ["text", 16],
    ["bubble", 4], ["text", 24],
  ]);
  expect(gaps(false)).toEqual([
    ["bubble", 0], ["worked", 24], ["delegates", 8], ["delegation", 0], ["delegation", 0], ["text", 16],
    ["bubble", 4], ["text", 24],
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
    ["bubble", 0, false], ["worked", 24, false], ["text", 16, false], ["files", 12, true],
    ["bubble", 4, false], ["worked", 24, false],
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

test("turn files come from the checkpoint and fall back to reported edits", () => {
  const items = [
    { itemId: "edit", turnId: "t", kind: "editDiff", path: "/repo/reported.txt", status: "completed", added: 1, removed: 0 },
    { itemId: "answer", turnId: "t", kind: "agentMsg" },
  ] as ItemView[];
  const files = (turn: TurnView) =>
    buildRows({
      ids: items.map((item) => item.itemId),
      item: (id) => items.find((item) => item.itemId === id),
      turns: [turn],
      isToggled: () => false,
    }).flatMap((row) => (row.kind === "files" ? row.files.map((file) => [file.path, file.added, file.removed]) : []));
  const ended = { turnId: "t", startedAt: 0, endedAt: 1 } as TurnView;
  expect(files(ended)).toEqual([["/repo/reported.txt", 1, 0]]);
  expect(files({ ...ended, checkpointFiles: [{ path: "src/real.rs", additions: 3, deletions: 2 }] })).toEqual([["src/real.rs", 3, 2]]);
  expect(files({ ...ended, checkpointFiles: [] })).toEqual([]);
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
