import { mount, View } from "nsh";
import { Window } from "nsh/desktop";
import { ThreadRow } from "../src/features/sidebar/ThreadRow";
import { restoreLocale } from "../src/i18n/locale";
import type { PullRequestView, ThreadView } from "../src/store/types";
import { restoreTheme } from "../src/ui/appearance";

type PullRequestSample = Pick<PullRequestView, "number"> & Partial<Pick<PullRequestView, "state" | "isDraft">>;

function pullRequests(samples: PullRequestSample[]): PullRequestView[] {
  return samples.map((sample) => ({
    host: "github.com",
    repository: "s1-test/demo",
    url: `https://github.com/s1-test/demo/pull/${sample.number}`,
    title: "Repair parser",
    isDraft: false,
    watching: false,
    ...sample,
  }) as PullRequestView);
}

function worktree(branch: string, status: Partial<NonNullable<ThreadView["gitStatus"]>> = {}): Partial<ThreadView> {
  return {
    worktreePath: `/Users/dev/worktrees/demo/${branch}`,
    branch,
    gitStatus: { branch, dirtyFiles: 0, ahead: 0, behind: 0, hasUpstream: true, ...status } as ThreadView["gitStatus"],
  };
}

const look = { icon: "rocket", color: "blue", asking: [], paused: false, unread: 0 } as unknown as NonNullable<ThreadView["workstream"]>;

const samples: Array<[id: string, title: string, extra: Partial<ThreadView>]> = [
  ["plain", "Explain the parser", {}],
  ["clean", "Clean worktree", worktree("clean")],
  ["dirty", "Uncommitted files", worktree("dirty", { dirtyFiles: 3 })],
  ["ahead", "Unpushed commits", worktree("ahead", { ahead: 2 })],
  ["setup", "Worktree being set up", { ...worktree("setup"), worktreeSetup: "creating" }],
  ["problem", "Checkout on another branch", { ...worktree("problem"), branch: "expected" }],
  ["open", "One open pull request", { ...worktree("open"), pullRequests: pullRequests([{ number: 11, state: "open" }]) }],
  ["draft", "One draft pull request", { ...worktree("draft"), pullRequests: pullRequests([{ number: 12, state: "open", isDraft: true }]) }],
  ["pending", "Status still loading", { pullRequests: pullRequests([{ number: 13 }]) }],
  ["open-many", "Three open pull requests", {
    pullRequests: pullRequests([{ number: 14, state: "open" }, { number: 15, state: "open" }, { number: 16, state: "open" }]),
  }],
  ["mixed", "One open, two merged", {
    pullRequests: pullRequests([{ number: 17, state: "merged" }, { number: 18, state: "open" }, { number: 19, state: "merged" }]),
  }],
  ["merged", "One merged pull request", { ...worktree("merged"), pullRequests: pullRequests([{ number: 20, state: "merged" }]) }],
  ["merged-many", "Three merged pull requests", {
    pullRequests: pullRequests([{ number: 21, state: "merged" }, { number: 22, state: "merged" }, { number: 23, state: "merged" }]),
  }],
  ["merged-closed", "One merged, one closed", {
    pullRequests: pullRequests([{ number: 24, state: "closed" }, { number: 25, state: "merged" }]),
  }],
  ["asking", "Needs an answer", { waitingOnUser: true }],
  ["working", "Agent at work", { status: "running", busy: true, runStartedAt: Date.now() - 750_000 }],
  ["subagent", "Subagent at work", { backgroundWaiting: true, backgroundRunning: true }],
  ["failed", "Failed run", { status: "failed" }],
  ["waiting", "Waiting for checks", { backgroundWaiting: true }],
  ["fresh", "New reply", { newsAt: Date.now() + 60_000 }],
  ["project", "A quiet project", { workstream: look }],
  ["paused", "A paused project", { workstream: { ...look, paused: true } }],
  ["closed", "Closed without merging", { ...worktree("closed"), pullRequests: pullRequests([{ number: 26, state: "closed" }]) }],
];

const threads = samples.map(([id, title, extra], index) => ({
  envId: "local",
  threadId: id,
  title,
  status: "completed",
  agentId: "claude",
  busy: false,
  backgroundWaiting: false,
  backgroundRunning: false,
  background: [],
  runningSubagents: 0,
  worktreeMembers: 1,
  pullRequests: [],
  archived: false,
  done: false,
  issues: [],
  createdAt: Date.now() - (index + 1) * 3_600_000,
  updatedAt: Date.now() - (index + 1) * 3_600_000,
  newsAt: 0,
  ...extra,
}) as ThreadView);

restoreLocale();
restoreTheme();
mount(() => (
  <Window id="main">
    <View class="h-full w-full flex-row bg-background">
      <View class="h-full w-[300px] gap-px bg-sidebar p-2" testID="sidebar">
        <Each of={threads} key={(thread) => thread.threadId}>{(thread) => <ThreadRow thread={thread()} />}</Each>
      </View>
    </View>
  </Window>
));
