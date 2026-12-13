import { expect, test } from "nsh/test";
import type { PullRequestView, ThreadView } from "../../store/types";
import { gitHintKind, pullRequestMark, threadPullRequests } from "./gitHint";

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
const draft: Sample = { state: "open", isDraft: true };
const merged: Sample = { state: "merged" };
const closed: Sample = { state: "closed" };

test("checkout states alone leave the row unmarked", () => {
  expect(pullRequestMark(thread({}))).toBeNull();
  expect(pullRequestMark(thread(worktree()))).toBeNull();
  expect(pullRequestMark(thread(worktree({ dirtyFiles: 3 })))).toBeNull();
  expect(pullRequestMark(thread(worktree({ ahead: 2 })))).toBeNull();
  expect(pullRequestMark(thread({ ...worktree(), worktreeSetup: "creating" }))).toBeNull();
  expect(pullRequestMark(thread({ ...worktree(), branch: "expected" }))).toBeNull();
});

test("one pull request shows its icon without a count", () => {
  expect(pullRequestMark(thread({ pullRequests: pullRequests([open]) }))).toEqual({ icon: "pull-request", tone: "success", extra: 0 });
  expect(pullRequestMark(thread({ pullRequests: pullRequests([draft]) }))).toEqual({ icon: "pull-request", tone: "3", extra: 0 });
  expect(pullRequestMark(thread({ pullRequests: pullRequests([{}]) }))).toEqual({ icon: "pull-request", tone: "3", extra: 0 });
  expect(pullRequestMark(thread({ pullRequests: pullRequests([merged]) }))).toEqual({ icon: "merged", tone: "merged", extra: 0 });
});

test("several pull requests count the others beside one icon", () => {
  expect(pullRequestMark(thread({ pullRequests: pullRequests([open, open, open]) }))).toEqual({ icon: "pull-request", tone: "success", extra: 2 });
  expect(pullRequestMark(thread({ pullRequests: pullRequests([merged, merged, merged]) }))).toEqual({ icon: "merged", tone: "merged", extra: 2 });
});

test("an open pull request outranks merged ones", () => {
  expect(pullRequestMark(thread({ pullRequests: pullRequests([merged, open, merged]) }))).toEqual({ icon: "pull-request", tone: "success", extra: 2 });
  expect(pullRequestMark(thread({ pullRequests: pullRequests([merged, draft]) }))).toEqual({ icon: "pull-request", tone: "3", extra: 1 });
});

test("closed pull requests never lead the mark but count beside it like the summary", () => {
  expect(pullRequestMark(thread({ pullRequests: pullRequests([closed]) }))).toBeNull();
  expect(pullRequestMark(thread({ pullRequests: pullRequests([closed, merged]) }))).toEqual({ icon: "merged", tone: "merged", extra: 1 });
  expect(pullRequestMark(thread({ pullRequests: pullRequests([closed, open, closed]) }))).toEqual({ icon: "pull-request", tone: "success", extra: 2 });
  expect(gitHintKind(thread({ pullRequests: pullRequests([closed]) }))).toBe("pr");
});

test("the branch pull request stands in only while open on the expected checkout", () => {
  const [branchOpen] = pullRequests([open]);
  const [branchMerged] = pullRequests([merged]);
  expect(pullRequestMark(thread(worktree({ pr: branchOpen })))).toEqual({ icon: "pull-request", tone: "success", extra: 0 });
  expect(threadPullRequests(thread(worktree({ pr: branchMerged })))).toEqual([]);
  expect(threadPullRequests(thread({ ...worktree({ pr: branchOpen }), branch: "expected" }))).toEqual([]);
  expect(threadPullRequests(thread({ ...worktree({ pr: branchOpen }), worktreePath: undefined }))).toEqual([]);
  expect(gitHintKind(thread(worktree({ pr: branchMerged })))).toBe("clean");
});
