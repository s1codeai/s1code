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
