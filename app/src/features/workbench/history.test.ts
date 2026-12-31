import { expect, test } from "nsh/test";
import type { GitHistoryCommitView, ThreadView } from "../../store/types";
import { commitAge, commitBody, historyChips, historyInputs, shortBranch } from "./history";

function item(refs: GitHistoryCommitView["refs"], extra: Partial<GitHistoryCommitView> = {}): GitHistoryCommitView {
  return {
    commit: { sha: "a41f9c2", short: "a41f9c2", subject: "Subject", author: "S1EGG", timeMs: 0 },
    message: "Subject",
    refs,
    threads: [],
    pullRequests: [],
    sync: null,
    row: { column: 0, columns: 1, edges: [], bottom: [] },
    ...extra,
  } as GitHistoryCommitView;
}

const current = "s1code/sidebar-hover-menu";

test("branch chips drop the prefix they share with the current branch", () => {
  expect(shortBranch("s1code/row-primitives", current)).toBe("row-primitives");
  expect(shortBranch("main", current)).toBe("main");
  expect(shortBranch("feature/x", null)).toBe("feature/x");
  expect(shortBranch("s1code", "s1code")).toBe("s1code");
});

test("the current branch is left to the header and its remote shows only the remote name", () => {
  const chips = historyChips(item([
    { name: current, kind: "branch", current: true },
    { name: `origin/${current}`, kind: "remote", current: false },
  ]), current);
  expect(chips).toEqual([{ kind: "remote", label: "origin", name: `origin/${current}` }]);
});

test("a local branch and its remote on the same commit become one chip", () => {
  const chips = historyChips(item([
    { name: "main", kind: "branch", current: false },
    { name: "origin/main", kind: "remote", current: false },
    { name: "origin/HEAD", kind: "remote", current: false },
    { name: "v0.1.3", kind: "tag", current: false },
  ]), current);
  expect(chips).toEqual([
    { kind: "branch", label: "main", name: "main", remote: "origin" },
    { kind: "tag", label: "v0.1.3", name: "v0.1.3" },
  ]);
});

test("pull requests and chats follow the refs", () => {
  const chips = historyChips(item([{ name: "origin/s1code/other", kind: "remote", current: false }], {
    pullRequests: [{ number: 128, state: "open", draft: false }],
    threads: [{ threadId: "thr_1", title: "Fix the sidebar", worktree: false }],
  } as Partial<GitHistoryCommitView>), current);
  expect(chips.map((chip) => chip.kind)).toEqual(["remote", "pr", "thread"]);
  expect(chips[0]).toEqual({ kind: "remote", label: "other", name: "origin/s1code/other" });
});

test("a chat label follows the chat's current title", () => {
  const commit = item([], { threads: [{ threadId: "thr_1", title: "Old title", worktree: false }, { threadId: null, title: "From an older machine", worktree: false }] });
  const titles = historyChips(commit, current, (id) => id === "thr_1" ? "New title" : undefined).map((chip) => chip.kind === "thread" && chip.thread.title);
  expect(titles).toEqual(["New title", "From an older machine"]);
});

test("the history is read again for commits, branches and pull requests, not for titles, line counts or checks", () => {
  const pr = { host: "github.com", repository: "s1-test/demo", number: 7, state: "open", isDraft: false, checksState: "pending", title: "Draft" };
  const status = { branch: "topic", headSha: "a", ahead: 0, behind: 0, hasUpstream: true, dirtyFiles: 1, workingTree: { insertions: 1, deletions: 0 }, refsRevision: 1 };
  const chat = { threadId: "thr_1", title: "Old", branch: "topic", pullRequests: [pr], gitStatus: status } as unknown as ThreadView;
  const read = (change: object = {}) => {
    const next = { ...chat, ...change } as ThreadView;
    return historyInputs(next, [next]);
  };
  expect(read({ title: "New" })).toBe(read());
  expect(read({ gitStatus: { ...status, dirtyFiles: 4, workingTree: { insertions: 90, deletions: 3 } } })).toBe(read());
  expect(read({ pullRequests: [{ ...pr, checksState: "success", title: "Ready" }] })).toBe(read());
  expect(read({ gitStatus: { ...status, headSha: "b" } })).not.toBe(read());
  expect(read({ gitStatus: { ...status, dirtyFiles: 0 } })).not.toBe(read());
  expect(read({ gitStatus: { ...status, refsRevision: 2 } })).not.toBe(read());
  expect(read({ branch: "other" })).not.toBe(read());
  expect(read({ pullRequests: [{ ...pr, state: "merged" }] })).not.toBe(read());
});

test("the time column is short for recent commits and a date for older ones", () => {
  const now = new Date(2026, 11, 21, 14, 16).getTime();
  expect(commitAge(now - 14 * 60_000, now)).toBe("14m");
  expect(commitAge(now - 3 * 3_600_000, now)).toBe("3h");
  expect(commitAge(now - 2 * 86_400_000, now)).toBe("2d");
  expect(commitAge(new Date(2026, 11, 11).getTime(), now)).toBe("Dec 11");
  expect(commitAge(new Date(2025, 2, 3).getTime(), now)).toBe("Mar 2025");
});

test("the body skips the subject line", () => {
  expect(commitBody("Subject\n\nFirst line.\nSecond line.\n")).toBe("First line.\nSecond line.");
  expect(commitBody("Subject only")).toBe("");
});
