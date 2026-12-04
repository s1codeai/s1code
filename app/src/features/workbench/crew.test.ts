import { expect, test } from "nsh/test";
import type { ThreadView } from "../../store/client";
import { crewCounts, crewDuration, crewRows, crewState } from "./crew";

function thread(threadId: string, parentThreadId: string | undefined, extra: Partial<ThreadView> = {}): ThreadView {
  return {
    envId: "local",
    threadId,
    parentThreadId,
    status: "idle",
    busy: false,
    archived: false,
    creationSource: "delegation",
    createdAt: Number(threadId.replace(/\D/g, "") || 0),
    ...extra,
  } as ThreadView;
}

test("crew rows walk nested subagents with rails for open ancestors", () => {
  const root = thread("root", undefined);
  const all = [
    root,
    thread("c2", "root"),
    thread("c1", "root"),
    thread("g1", "c1"),
    thread("side", "root", { creationSource: "sideChat" }),
    thread("old", "root", { archived: true }),
    thread("far", "root", { envId: "remote" }),
  ];
  const rows = crewRows(root, all);
  expect(rows.map((row) => [row.thread.threadId, row.depth, row.last, row.rails])).toEqual([
    ["c1", 0, false, []],
    ["g1", 1, true, [true]],
    ["c2", 0, true, []],
  ]);
});

test("crew rows stop on a parent cycle", () => {
  const root = thread("root", "c1");
  const rows = crewRows(root, [root, thread("c1", "root")]);
  expect(rows.map((row) => row.thread.threadId)).toEqual(["c1"]);
});

test("crew state prefers approvals and live work over stored results", () => {
  expect(crewState(thread("a", "r", { status: "running" }), false)).toBe("running");
  expect(crewState(thread("a", "r", { busy: true }), true)).toBe("waiting");
  expect(crewState(thread("a", "r", { status: "waitingApproval" }), false)).toBe("waiting");
  expect(crewState(thread("a", "r", { delegationResult: { status: "completed", completedAt: 5 } }), false)).toBe("done");
  expect(crewState(thread("a", "r", { delegationResult: { status: "interrupted", completedAt: 5 } }), false)).toBe("failed");
  expect(crewState(thread("a", "r", { status: "cancelled" }), false)).toBe("stopped");
  expect(crewState(thread("a", "r"), false)).toBe("idle");
});

test("crew counts put work that needs you first", () => {
  expect(crewCounts(["done", "running", "waiting", "running"])).toEqual([
    { state: "waiting", count: 1 },
    { state: "running", count: 2 },
    { state: "done", count: 1 },
  ]);
});

test("crew duration only exists once a delegation settles", () => {
  expect(crewDuration(thread("a1000", "r"))).toBeUndefined();
  expect(crewDuration(thread("a1000", "r", { delegationResult: { status: "completed", completedAt: 4000 } }))).toBe(3000);
});
