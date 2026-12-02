import { expect, test } from "nsh/test";
import type { ItemView, TurnView } from "../../store/client";
import { buildRows, fileChanges } from "./rows";

test("a direct answer has no empty disclosure", () => {
  const answer = { itemId: "answer", turnId: "turn", kind: "agentMsg" } as ItemView;
  const rows = buildRows({
    ids: [answer.itemId],
    item: () => answer,
    turns: [{ turnId: "turn", startedAt: 0, endedAt: 100 } as TurnView],
    isOpen: () => false,
  });
  expect(rows.map((row) => row.kind)).toEqual(["text", "footer"]);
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
    isOpen: () => false,
  });
  expect(rows.map((row) => row.kind)).toEqual(["explored", "text", "explored"]);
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
    isOpen: (key) => key === "turn:turn",
  });
  expect(rows.map((row) => row.kind)).toEqual(["worked", "step", "step", "text", "footer"]);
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
      isOpen: () => open,
    });
    expect(rows.filter((row) => row.kind === "step" && row.itemId === "outcome").length).toBe(1);
  }
});
