import { expect, test } from "nsh/test";
import type { BackgroundWorkView, ItemView } from "../../store/types";
import { addsToLine, backgroundLine, runningOutput, splitWork, userLine, workHeading } from "./background";

function work(taskId: string, extra: Partial<BackgroundWorkView> = {}): BackgroundWorkView {
  return { taskId, kind: "command", holds: false, ...extra } as BackgroundWorkView;
}

test("no background work shows no line", () => {
  expect(backgroundLine([])).toBeNull();
});

test("a single named task reads waiting or running by whether it holds the thread", () => {
  expect(backgroundLine([work("m", { kind: "monitor", label: "Watch CI", holds: true })])?.title).toBe("Waiting · Watch CI");
  expect(backgroundLine([work("s", { command: "npm run dev\n# second line" })])?.title).toBe("Running · npm run dev");
});

test("a single unnamed task uses the kind noun", () => {
  const line = backgroundLine([work("a", { kind: "subagent", holds: true, progress: "reading ChatView.tsx" })]);
  expect(line?.title).toBe("Waiting on a subagent");
  expect(line?.detail).toBe("reading ChatView.tsx");
});

test("several tasks group by kind in T3 order with the newest progress", () => {
  const line = backgroundLine([
    work("c", { command: "npm run dev" }),
    work("a", { kind: "subagent", label: "Research T3 banner", holds: true, progress: "reading ChatView.tsx" }),
    work("b", { kind: "subagent", label: "Survey s1code", holds: true }),
  ]);
  expect(line?.title).toBe("Waiting on 2 subagents and 1 command");
  expect(line?.detail).toBe("Research T3 banner: reading ChatView.tsx");
});

test("pull request watches name the pull request and compact when there are several", () => {
  expect(backgroundLine([work("p", { kind: "monitor", pullRequestNumber: 10567, holds: true })])?.title).toBe("Waiting · Watching pull request #10567");
  expect(
    backgroundLine([work("p1", { kind: "monitor", pullRequestNumber: 12 }), work("p2", { kind: "monitor", pullRequestNumber: 34 })])?.title,
  ).toBe("Running · Watching pull requests #12 and #34");
});

test("a scheduled wakeup is named like T3", () => {
  expect(backgroundLine([work("w", { kind: "backgroundTask", scheduledAt: 1_800_000_000_000, holds: true })])?.title).toBe("Waiting · Scheduled wakeup");
});

test("details headings fall back to the kind noun", () => {
  expect(workHeading(work("x", { kind: "backgroundTask" }))).toBe("Background task");
  expect(workHeading(work("y", { label: "Dev server", command: "npm run dev" }))).toBe("Dev server");
});

test("work that only runs reads Running even when there are several", () => {
  const line = backgroundLine([work("s", { command: "npm run dev" }), work("w", { command: "vite build --watch" })]);
  expect(line?.waiting).toBe(false);
  expect(line?.title).toBe("Running 2 commands");
  expect(line?.detail).toBe("npm run dev, vite build --watch");
});

test("one holding task makes the whole line wait", () => {
  const line = backgroundLine([work("s", { command: "npm run dev" }), work("m", { kind: "monitor", label: "Watch CI", holds: true })]);
  expect(line?.waiting).toBe(true);
  expect(line?.title).toBe("Waiting on 1 command and 1 monitor");
});

test("every kind is grouped in T3 order with plurals", () => {
  const line = backgroundLine([
    work("t", { kind: "backgroundTask", holds: true }),
    work("m1", { kind: "monitor" }),
    work("m2", { kind: "monitor" }),
    work("c", {}),
    work("a", { kind: "subagent", holds: true }),
  ]);
  expect(line?.title).toBe("Waiting on 1 subagent, 1 command, 2 monitors and 1 background task");
});

test("a single unnamed task of each kind uses its own noun", () => {
  expect(backgroundLine([work("c")])?.title).toBe("Running a command");
  expect(backgroundLine([work("m", { kind: "monitor" })])?.title).toBe("Running a monitor");
  expect(backgroundLine([work("t", { kind: "backgroundTask", holds: true })])?.title).toBe("Waiting on a background task");
});

test("labels win over commands and are trimmed", () => {
  expect(backgroundLine([work("s", { label: "  Dev server  ", command: "npm run dev" })])?.title).toBe("Running · Dev server");
  expect(backgroundLine([work("s", { label: "   ", command: "  npm run dev  " })])?.title).toBe("Running · npm run dev");
});

test("a named subagent shows its live progress", () => {
  const line = backgroundLine([work("a", { kind: "subagent", label: "Parser reviewer", holds: true, progress: "Reading the parser change.", startedAt: 1 })]);
  expect(line?.title).toBe("Waiting · Parser reviewer");
  expect(line?.detail).toBe("Reading the parser change.");
});

test("pull request watches compact beside other work", () => {
  const line = backgroundLine([
    work("p1", { kind: "monitor", pullRequestNumber: 12, holds: true }),
    work("p2", { kind: "monitor", pullRequestNumber: 34 }),
    work("s", { command: "npm run dev" }),
  ]);
  expect(line?.title).toBe("Waiting on 1 command and 2 monitors");
  expect(line?.detail).toBe("Watching pull requests #12 and #34, npm run dev");
});

test("three pull request watches list every number", () => {
  const watches = [12, 34, 56].map((number) => work(`p${number}`, { kind: "monitor", pullRequestNumber: number }));
  expect(backgroundLine(watches)?.title).toBe("Running · Watching pull requests #12, #34 and #56");
});

test("details headings name pull requests and scheduled wakeups", () => {
  expect(workHeading(work("p", { kind: "monitor", pullRequestNumber: 7 }))).toBe("Watching pull request #7");
  expect(workHeading(work("w", { kind: "backgroundTask", scheduledAt: 5 }))).toBe("Scheduled wakeup");
  expect(workHeading(work("a", { kind: "subagent" }))).toBe("Subagent");
  expect(workHeading(work("m", { kind: "monitor" }))).toBe("Monitor");
});

test("a single line needs Details for extra fields or live command text", () => {
  const task = work("s", { command: "make", itemId: "run" });
  const item = { itemId: "run", kind: "execCommand", status: "running", outputHead: "", outputTail: "" } as ItemView;
  expect(addsToLine(task)).toBe(false);
  expect(addsToLine({ ...task, label: "Build" })).toBe(true);
  expect(addsToLine({ ...task, command: "make\nmake test" })).toBe(true);
  expect(addsToLine(work("s", { kind: "subagent", childThreadId: "child" }))).toBe(true);
  expect(runningOutput(task, item)).toBeUndefined();
  const printed = { ...item, outputHead: "ready" };
  expect(runningOutput(task, printed)).toBe(printed);
  expect(runningOutput(task, { ...printed, status: "completed" })).toBeUndefined();
  expect(runningOutput(task, { ...printed, itemId: "other" })).toBeUndefined();
  expect(runningOutput({ ...task, kind: "monitor" }, printed)).toBeUndefined();
  expect(runningOutput(work("watch", { kind: "monitor", pullRequestNumber: 73 }), printed)).toBeUndefined();
});

test("work only the user can end gets its own line apart from the rest", () => {
  const login = work("login", { label: "GitHub sign-in", command: "gh auth login --web", holds: true, needsUserAction: true });
  const unlock = work("unlock", { command: "adb wait-for-device", holds: true, needsUserAction: true });
  const server = work("server", { command: "npm run dev" });
  const split = splitWork([server, login, unlock]);
  expect(split.user.map((item) => item.taskId)).toEqual(["login", "unlock"]);
  expect(split.rest.map((item) => item.taskId)).toEqual(["server"]);
  expect(userLine(split.user)).toEqual({ waiting: true, title: "Waiting on you", detail: "GitHub sign-in, adb wait-for-device" });
  expect(userLine(split.rest.filter((item) => item.needsUserAction))).toBeNull();
  expect(backgroundLine(split.rest)?.title).toBe("Running · npm run dev");
});
