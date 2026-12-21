import { expect, test } from "nsh/test";
import type { GitHistoryCommitView } from "../../store/types";
import { commitAge, commitBody, historyChips, shortBranch } from "./history";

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
    threads: [{ title: "Fix the sidebar", worktree: false }],
  } as Partial<GitHistoryCommitView>), current);
  expect(chips.map((chip) => chip.kind)).toEqual(["remote", "pr", "thread"]);
  expect(chips[0]).toEqual({ kind: "remote", label: "other", name: "origin/s1code/other" });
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
