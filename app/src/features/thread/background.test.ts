import { expect, test } from "nsh/test";
import type { BackgroundWorkView } from "../../store/types";
import { backgroundLine, workHeading } from "./background";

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
