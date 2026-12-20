import { expect, test } from "nsh/test";
import type { ApprovalView, ThreadView } from "../../store/types";
import { crewCounts, crewDuration, crewMembers, crewRows, crewState, crewSummary, featuredMember, showCrewGraph } from "./crew";

function thread(threadId: string, parentThreadId: string | undefined, extra: Partial<ThreadView> = {}): ThreadView {
  return {
    envId: "local",
    threadId,
    parentThreadId,
    status: "idle",
    busy: false,
    archived: false,
    settled: false,
    creationSource: "mcp",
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
    thread("sub-side", "side"),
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

test("crew keeps live descendants when their parent is archived and uses current progress", () => {
  const root = thread("root", undefined);
  const archived = thread("old", "root", {
    archived: true, background: [{ kind: "subagent", childThreadId: "g1", progress: "Reading the parser", taskId: "t", holds: true, needsUserAction: false }],
  });
  const rows = crewRows(root, [archived, thread("g1", "old", { status: "running" })]);
  expect(rows.map((row) => [row.thread.threadId, row.progress])).toEqual([["g1", "Reading the parser"]]);
});

test("a child waiting on the user reads as waiting without counting a request", () => {
  const root = thread("root", undefined);
  const child = thread("c1", "root", { status: "completed", waitingOnUser: true, background: [] });
  const [member] = crewMembers(root, [root, child], [], true);
  expect(member?.state).toBe("waiting");
  expect(member?.requests).toBe(0);
  expect(crewMembers(root, [root, child], [], false)[0]?.state).not.toBe("waiting");
});

test("crew state prefers approvals and live work over stored results", () => {
  expect(crewState(thread("a", "r", { status: "running" }), false)).toBe("running");
  expect(crewState(thread("a", "r", { busy: true }), true)).toBe("waiting");
  expect(crewState(thread("a", "r", { status: "waitingApproval" }), false)).toBe("blocked");
  expect(crewState(thread("a", "r", { delegationResult: { status: "completed", completedAt: 5 } }), false)).toBe("done");
  expect(crewState(thread("a", "r", { delegationResult: { status: "interrupted", completedAt: 5 } }), false)).toBe("interrupted");
  expect(crewState(thread("a", "r", { status: "cancelled" }), false)).toBe("stopped");
  expect(crewState(thread("a", "r"), false)).toBe("idle");
});

test("crew summary counts actionable requests once and suppresses stale offline reminders", () => {
  const root = thread("root", undefined);
  const all = [
    thread("c1", "root", { pendingRequest: "approval" }),
    thread("c2", "root", { status: "failed" }),
    thread("g1", "c2", { pendingRequest: "question" }),
    thread("c3", "root", { busy: true }),
  ];
  const approval = { envId: "local", threadId: "c1", requestId: "one" } as ApprovalView;
  const approvals = [approval, approval, { ...approval, requestId: "two" }, { ...approval, envId: "far" }];
  const members = crewMembers(root, all, approvals, true);
  expect(crewSummary(members)).toEqual({ count: 4, waiting: 3, failed: true, running: true });
  expect(featuredMember(members)?.thread.threadId).toBe("c1");
  expect(showCrewGraph(members)).toBe(false);
  const cached = crewMembers(root, all, approvals, false);
  expect(crewSummary(cached).waiting).toBe(0);
  expect(crewSummary(cached).running).toBe(false);
});

test("only two or three direct tasks get a graph, and hidden members still count", () => {
  const root = thread("root", undefined);
  const all = [thread("c1", "root"), thread("c2", "root"), thread("c3", "root")];
  const members = crewMembers(root, all, [], true);
  expect(showCrewGraph(members.slice(0, 1))).toBe(false);
  expect(showCrewGraph(members.slice(0, 2))).toBe(true);
  expect(showCrewGraph(members)).toBe(true);
  expect(showCrewGraph(crewMembers(root, [...all, thread("c4", "root")], [], true))).toBe(false);
  expect(showCrewGraph(crewMembers(root, [thread("c1", "root"), thread("g1", "c1")], [], true))).toBe(false);
  expect(crewMembers(root, [thread("old", "root", { archived: true })], [], true)).toEqual([]);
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
