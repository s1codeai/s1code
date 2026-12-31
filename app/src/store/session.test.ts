import { expect, test } from "nsh/test";
import { absolutePath, descendantsOf, groupApprovals, indexThreads, isHostPath, mergeThreadRows, threadKey, threadOf } from "./session";
import type { ApprovalView, ThreadView } from "./types";

const thread = (threadId: string, parentThreadId?: string, archived = false) =>
  ({ envId: "local", threadId, parentThreadId, archived }) as ThreadView;
const approval = (threadId: string, envId = "local") => ({ envId, threadId }) as ApprovalView;

test("a path on the machine itself is never joined to the workspace", () => {
  const inWorktree = { ...thread("root"), worktreePath: "/work/app" } as ThreadView;
  for (const path of ["/tmp/a.md", "~/a.md", "C:\\Users\\me\\a.md", "d:/files/a.md"]) {
    expect(isHostPath(path)).toBe(true);
    expect(absolutePath(inWorktree, path)).toBe(path);
  }
  for (const path of ["src/a.md", "c:a.md", "C/a.md"]) {
    expect(isHostPath(path)).toBe(false);
    expect(absolutePath(inWorktree, path)).toBe(`/work/app/${path}`);
  }
});

test("a thread link to an unknown environment has no match", () => {
  expect(threadOf("missing", "constructor")).toBe(undefined);
});

test("approvals reach ancestors in request order and stay in their environment", () => {
  const root = thread("root");
  const remote = { ...root, envId: "remote" };
  const nested = approval("child");
  const own = approval("root");
  const other = approval("root", "remote");
  const grouped = groupApprovals(
    indexThreads([root, remote, thread("middle", "root", true), thread("child", "middle")]),
    [nested, other, approval("middle"), own, approval("missing")],
  );
  expect(grouped.get(threadKey(root))).toEqual([nested, own]);
  expect(grouped.get(threadKey(remote))).toEqual([other]);
  expect(grouped.get(threadKey(nested))).toEqual([nested]);
  expect(grouped.has(threadKey(approval("middle")))).toBe(false);
  expect(grouped.has(threadKey(approval("missing")))).toBe(false);
});

test("a cycle cannot repeat an approval", () => {
  const pending = approval("a");
  const grouped = groupApprovals(indexThreads([thread("a", "b"), thread("b", "a")]), [pending]);
  expect(grouped.get(threadKey(pending))).toEqual([pending]);
});

test("descendants stay in their environment and in breadth-first order across archives and cycles", () => {
  const root = thread("root", "child");
  const first = thread("first", "root", true);
  const side = { ...thread("side", "root"), creationSource: "sideChat" as const };
  const child = thread("child", "first");
  const other = { ...first, envId: "remote" };
  expect(descendantsOf(root, [child, root, other, first, side])).toEqual([first, side, child]);
});

test("a partial thread update merges sorted rows without modifying the last snapshot", () => {
  const row = (id: string, updatedAt: number) => ({ ...thread(id), updatedAt });
  const a = row("a", 4);
  const b = row("b", 3);
  const c = row("c", 3);
  const d = row("d", 2);
  const previous = [a, b, c, d];
  const earlier = row("d", 3);
  const later = row("a", 3);
  const replaced: ThreadView[] = [];
  const reordered = mergeThreadRows(previous, [later, earlier], replaced);
  expect(replaced).toEqual([a, d]);
  expect(reordered).toEqual([later, b, c, earlier]);
  expect(reordered[1]).toBe(b);
  expect(reordered[2]).toBe(c);
  expect(previous).toEqual([a, b, c, d]);
  const first = row("d", 8);
  const last = row("b", 1);
  expect(mergeThreadRows(reordered, [first, last])).toEqual([first, later, c, last]);
  const inserted = row("new", 7);
  const touched: ThreadView[] = [];
  const changed = mergeThreadRows(reordered, [inserted], touched, ["a", "d"]);
  expect(changed).toEqual([inserted, b, c]);
  expect(changed[1]).toBe(b);
  expect(touched).toEqual([later, earlier]);
  expect(mergeThreadRows(changed, [], [], ["new"])).toEqual([b, c]);
  expect(mergeThreadRows(changed, [])).toBe(changed);
});

test("multiple family readers share the same snapshot index but discard it for the next snapshot", () => {
  const root = thread("r");
  const child = thread("c", "r");
  let reads = 0;
  const unrelated = { ...thread("u"), get parentThreadId() { reads++; return "elsewhere"; } };
  const rows = [root, child, unrelated];
  expect(descendantsOf(root, rows)).toEqual([child]);
  reads = 0;
  expect(descendantsOf(root, rows)).toEqual([child]);
  expect(descendantsOf(child, rows)).toEqual([]);
  expect(reads).toBe(0);
  const next = thread("next", "c");
  expect(descendantsOf(root, [...rows, next])).toEqual([child, next]);
});
