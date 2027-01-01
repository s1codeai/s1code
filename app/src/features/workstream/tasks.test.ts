import { expect, test } from "nsh/test";
import type { TaskRowView } from "../../store/types";
import { chatsOfTasks, inGroup, mayStart, partsOf, shownRows } from "./tasks";

const task = (taskId: string, change: Partial<TaskRowView> = {}): TaskRowView => ({
  taskId, title: taskId, stage: "idea", group: "idea", met: 0, checks: 0, sentBack: false, filling: false, asks: false, waitsForChecks: false, goesOn: false,
  createdAt: 1, updatedAt: 1, ...change,
});

test("new ideas and the last finished come first, work keeps the order of the list", () => {
  const tasks = [task("a"), task("b", { createdAt: 2 }), task("c", { createdAt: 2 }), task("q", { group: "queued", createdAt: 1 }), task("r", { group: "queued", createdAt: 9 })];
  expect(inGroup(tasks, "idea").map((row) => row.taskId)).toEqual(["b", "c", "a"]);
  expect(inGroup(tasks, "queued").map((row) => row.taskId)).toEqual(["q", "r"]);
});

test("the open task stays in a shortened group", () => {
  const tasks = Array.from({ length: 9 }, (_, at) => task(`t${at}`));
  const shown = shownRows(tasks, 5, (row) => row.taskId === "t7");
  expect(shown.rows.map((row) => row.taskId)).toEqual(["t0", "t1", "t2", "t3", "t4", "t7"]);
  expect(shown.hidden).toBe(3);
  expect(shownRows(tasks.slice(0, 5), 5, () => false).hidden).toBe(0);
});

test("an idea with a question waits, and the chats of tasks are not listed twice", () => {
  expect(mayStart(task("a"))).toBe(true);
  expect(mayStart(task("a", { question: "Which?" }))).toBe(false);
  expect(mayStart(task("a", { stage: "queue" }))).toBe(false);
  const tasks = [task("a", { chat: "thr_1", reviewer: "thr_2", note: "n" }), task("b", { note: "n" }), task("c")];
  expect([...chatsOfTasks(tasks)]).toEqual(["thr_1", "thr_2"]);
  expect(partsOf(tasks, "n").map((row) => row.taskId)).toEqual(["a", "b"]);
});
