import { expect, test } from "nsh/test";
import { terminalNumber } from "../features/workbench/tabs";
import { openThread } from "../store/selection";
import { LOCAL, threadKey } from "../store/session";
import { orderPanes, startWorkbenchPane, terminalPane, workbenchPanes } from "./panes";

test("a terminal keeps its number when its tab moves or its shell restarts", () => {
  const thread = { envId: LOCAL, threadId: "numbered" };
  openThread(thread.threadId, thread.envId);
  const start = (id: string, replaced?: string) => startWorkbenchPane(threadKey(thread), { kind: "terminal", terminalId: null, write: () => {} }, replaced).finish(terminalPane(id));
  start("a");
  start("b");
  const numbers = () => workbenchPanes().map((pane) => [pane.id, terminalNumber(pane.id)]);
  expect(numbers()).toEqual([["term:a", 1], ["term:b", 2]]);
  orderPanes(["term:b", "term:a"]);
  expect(numbers()).toEqual([["term:b", 2], ["term:a", 1]]);
  start("c", "term:a");
  expect(numbers()).toEqual([["term:b", 2], ["term:c", 1]]);
  orderPanes(["term:c"]);
  expect(numbers()).toEqual([["term:b", 2], ["term:c", 1]]);
});
