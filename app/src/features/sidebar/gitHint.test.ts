import { expect, test } from "nsh/test";
import type { PullRequestView, ThreadView } from "../../store/types";
import { gitHintKind, threadPullRequests } from "./gitHint";

type Sample = Partial<Pick<PullRequestView, "state" | "isDraft">>;

function pullRequests(samples: Sample[]): PullRequestView[] {
  return samples.map((sample, index) => ({ host: "github.com", repository: "s1/demo", number: index + 1, url: "", isDraft: false, watching: false, ...sample }) as PullRequestView);
}

function thread(extra: Partial<ThreadView>): ThreadView {
  return { envId: "local", threadId: "t", title: "", status: "completed", pullRequests: [], ...extra } as ThreadView;
}

function worktree(status: Partial<NonNullable<ThreadView["gitStatus"]>> = {}): Partial<ThreadView> {
  return {
    worktreePath: "/worktrees/demo/feature",
    branch: "feature",
    gitStatus: { branch: "feature", dirtyFiles: 0, ahead: 0, behind: 0, hasUpstream: true, ...status } as ThreadView["gitStatus"],
  };
}

const open: Sample = { state: "open" };
const merged: Sample = { state: "merged" };
const closed: Sample = { state: "closed" };

test("the branch pull request stands in only while open on the expected checkout", () => {
  const [branchOpen] = pullRequests([open]);
  const [branchMerged] = pullRequests([merged]);
  expect(threadPullRequests(thread(worktree({ pr: branchOpen })))).toEqual([branchOpen]);
  expect(gitHintKind(thread({ pullRequests: pullRequests([closed]) }))).toBe("pr");
  expect(threadPullRequests(thread(worktree({ pr: branchMerged })))).toEqual([]);
  expect(threadPullRequests(thread({ ...worktree({ pr: branchOpen }), branch: "expected" }))).toEqual([]);
  expect(threadPullRequests(thread({ ...worktree({ pr: branchOpen }), worktreePath: undefined }))).toEqual([]);
  expect(gitHintKind(thread(worktree({ pr: branchMerged })))).toBe("clean");
});

test("the sidebar prefers uncommitted work over sync counts and linked pull requests", () => {
  const checkout = { ...worktree({ dirtyFiles: 2, workingTree: { insertions: 284, deletions: 37 }, ahead: 2 }), pullRequests: pullRequests([open]) };
  expect(gitHintKind(thread(checkout))).toBe("dirty");
  expect(gitHintKind(thread({ ...checkout, worktreePath: undefined }))).toBe("dirty");
  expect(gitHintKind(thread({ ...worktree({ ahead: 2 }), pullRequests: pullRequests([open]) }))).toBe("sync");
  expect(gitHintKind(thread(worktree({ behind: 3 })))).toBe("sync");
  expect(gitHintKind(thread(worktree({ ahead: 2, behind: 3 })))).toBe("sync");
});

test("the sidebar distinguishes clean, unknown and file-only changes", () => {
  expect(gitHintKind(thread({}))).toBeNull();
  expect(gitHintKind(thread({ ...worktree(), gitStatus: null }))).toBe("unknown");
  expect(gitHintKind(thread({ ...worktree(), worktreePath: undefined }))).toBe("clean");
  expect(gitHintKind(thread(worktree({ dirtyFiles: 2, workingTree: { insertions: 0, deletions: 0 } })))).toBe("files");
  expect(gitHintKind(thread(worktree({ dirtyFiles: 1 })))).toBe("files");
  expect(gitHintKind(thread(worktree({ dirtyFiles: 1, workingTree: { insertions: 0, deletions: 8 } })))).toBe("dirty");
});

test("worktree problems take precedence over stale Git details", () => {
  const checkout = { ...worktree({ dirtyFiles: 2 }), pullRequests: pullRequests([open]) };
  expect(gitHintKind(thread({ ...checkout, worktreeRemoved: true }))).toBe("problem");
  expect(gitHintKind(thread({ ...checkout, worktreeRemoved: true, worktreeRecovery: "restorable" }))).toBe("removed");
  expect(gitHintKind(thread({ ...checkout, worktreeRecovery: "restoring" }))).toBe("setup");
  expect(gitHintKind(thread({ ...checkout, worktreeRecovery: "branchInUse" }))).toBe("problem");
  expect(gitHintKind(thread({ ...checkout, worktreeSetup: "creating" }))).toBe("setup");
  expect(gitHintKind(thread({ ...checkout, branch: "unexpected" }))).toBe("problem");
});

test("a retired checkout keeps the merged badge in the thread preview", () => {
  const retired = { ...worktree(), worktreeRemoved: true, gitStatus: null, pullRequests: pullRequests([merged]) };
  expect(gitHintKind(thread(retired))).toBe("pr");
  expect(gitHintKind(thread({ ...retired, worktreeRecovery: "restorable" }))).toBe("pr");
  expect(gitHintKind(thread({ ...retired, worktreeRecovery: "missing", pullRequests: pullRequests([merged, merged]) }))).toBe("pr");
  expect(gitHintKind(thread({ ...retired, pullRequests: pullRequests([closed, merged]) }))).toBe("pr");
  expect(gitHintKind(thread({ ...retired, pullRequests: pullRequests([merged, open]) }))).toBe("problem");
  expect(gitHintKind(thread({ ...retired, pullRequests: pullRequests([closed]) }))).toBe("problem");
  expect(gitHintKind(thread({ ...retired, worktreeRecovery: "failed" }))).toBe("problem");
  expect(gitHintKind(thread({ ...retired, worktreeSetup: "failed" }))).toBe("problem");
  expect(gitHintKind(thread({ ...worktree(), branch: "unexpected", pullRequests: pullRequests([merged]) }))).toBe("problem");
});
