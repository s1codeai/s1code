import { expect, test } from "nsh/test";
import type { BackgroundWorkView, ItemView } from "../../store/types";
import { backgroundEntries, entriesLabel, runningOutput, splitWork, workHeading } from "./background";

function work(taskId: string, extra: Partial<BackgroundWorkView> = {}): BackgroundWorkView {
  return { taskId, kind: "command", holds: false, ...extra } as BackgroundWorkView;
}

const label = (...tasks: BackgroundWorkView[]) => entriesLabel(backgroundEntries(tasks, []));

test("no background work names nothing", () => {
  expect(label()).toBe("");
});

test("one task shows its own name and several show a count", () => {
  expect(label(work("s", { command: "npm run dev\n# second line" }))).toBe("npm run dev");
  expect(label(work("s", { label: "  Dev server  ", command: "npm run dev" }))).toBe("Dev server");
  expect(label(work("s", { label: "   ", command: "  npm run dev  " }))).toBe("npm run dev");
  expect(label(work("p", { kind: "monitor", pullRequestNumber: 10567 }))).toBe("Watching pull request #10567");
  expect(label(work("w", { kind: "backgroundTask", scheduledAt: 1_800_000_000_000 }))).toBe("Scheduled wakeup");
  expect(label(work("c"))).toBe("Command");
  expect(label(work("s", { command: "npm run dev" }), work("m", { kind: "monitor", label: "Watch CI" }))).toBe("2 background tasks");
});

test("a child with a question is marked in its own row and listed once", () => {
  const reviewer = work("a", { kind: "subagent", label: "Parser reviewer", childThreadId: "child", progress: "Reading the parser change.", startedAt: 1 });
  const asking = [{ threadId: "child", title: "Parser reviewer" }, { threadId: "other", title: "Schema reviewer" }];
  const entries = backgroundEntries([reviewer, work("s", { command: "npm run dev" })], asking);
  expect(entries.map((entry) => [entry.id, entry.name, entry.asking])).toEqual([
    ["a", "Parser reviewer", true],
    ["s", "npm run dev", false],
    ["other", "Schema reviewer", true],
  ]);
  expect(entries[0]?.detail).toBe("Reading the parser change.");
  expect(entries[0]?.since).toBe(1);
  expect(entries[2]?.childThreadId).toBe("other");
});

test("details headings name the task or fall back to the kind noun", () => {
  expect(workHeading(work("x", { kind: "backgroundTask" }))).toBe("Background task");
  expect(workHeading(work("y", { label: "Dev server", command: "npm run dev" }))).toBe("Dev server");
  expect(workHeading(work("p", { kind: "monitor", pullRequestNumber: 7 }))).toBe("Watching pull request #7");
  expect(workHeading(work("w", { kind: "backgroundTask", scheduledAt: 5 }))).toBe("Scheduled wakeup");
  expect(workHeading(work("a", { kind: "subagent" }))).toBe("Subagent");
  expect(workHeading(work("m", { kind: "monitor" }))).toBe("Monitor");
});

test("only a running command with output shows it", () => {
  const task = work("s", { command: "make", itemId: "run" });
  const item = { itemId: "run", kind: "execCommand", status: "running", outputHead: "", outputTail: "" } as ItemView;
  expect(runningOutput(task, item)).toBeUndefined();
  const printed = { ...item, outputHead: "ready" };
  expect(runningOutput(task, printed)).toBe(printed);
  expect(runningOutput(task, { ...printed, status: "completed" })).toBeUndefined();
  expect(runningOutput(task, { ...printed, itemId: "other" })).toBeUndefined();
  expect(runningOutput({ ...task, kind: "monitor" }, printed)).toBeUndefined();
  expect(runningOutput(work("watch", { kind: "monitor", pullRequestNumber: 73 }), printed)).toBeUndefined();
});

test("work only the user can end is kept apart from the rest", () => {
  const login = work("login", { label: "GitHub sign-in", command: "gh auth login --web", holds: true, needsUserAction: true });
  const server = work("server", { command: "npm run dev" });
  const split = splitWork([server, login]);
  expect(split.user.map((item) => item.taskId)).toEqual(["login"]);
  expect(split.rest.map((item) => item.taskId)).toEqual(["server"]);
});
