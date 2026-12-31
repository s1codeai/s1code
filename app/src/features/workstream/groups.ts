import type { ChatFilter } from "../../shared/projectPanel";
import { isDone } from "../../store/session";
import type { PullRequestFocus, PullRequestView, ThreadView } from "../../store/types";
import type { CrewMember, CrewState } from "../workbench/crew";

export type ChatGroup = "waiting" | "ready" | "running" | "queued" | "idle" | "done";
const order: Record<ChatGroup, number> = { waiting: 0, ready: 1, running: 2, queued: 3, idle: 4, done: 5 };

const byState: Record<CrewState, ChatGroup> = {
  waiting: "waiting",
  failed: "waiting",
  interrupted: "waiting",
  blocked: "running",
  running: "running",
  starting: "running",
  queued: "queued",
  done: "idle",
  stopped: "idle",
  idle: "idle",
};

const byPullRequest: Record<PullRequestFocus, ChatGroup> = {
  ready: "ready", noChecks: "ready", noReview: "ready", verifyMerge: "ready",
  conflicts: "waiting", failing: "waiting", cancelled: "waiting", actionRequired: "waiting", changesRequested: "waiting", behind: "waiting",
  unverifiedChecks: "waiting", noMethod: "waiting",
  pending: "running", queued: "running", incomplete: "running",
  draft: "idle", reviewRequired: "idle", merged: "idle", closed: "idle",
};

export const openPullRequestOf = (thread: ThreadView): PullRequestView | undefined => thread.pullRequests.find((pr) => pr.state === "open");

export function chatGroup(member: Pick<CrewMember, "state" | "thread">): ChatGroup {
  if (isDone(member.thread)) return "done";
  if (member.thread.awaitingSlot) return "queued";
  const group = byState[member.state];
  if (group !== "idle") return group;
  const pr = openPullRequestOf(member.thread);
  if (!pr) return "idle";
  if (pr.isDraft) return "idle";
  if (pr.repairs > 0 && pr.checksState !== "passing") return "running";
  return pr.focus ? byPullRequest[pr.focus] : "idle";
}

export type ChatRowData = { member: CrewMember; group: ChatGroup };

export const chatRows = (members: CrewMember[], filter: ChatFilter): ChatRowData[] =>
  members
    .map((member) => ({ member, group: chatGroup(member) }))
    .filter(({ group }) => (group === "done") === (filter === "done"))
    .sort((a, b) => order[a.group] - order[b.group] || b.member.thread.updatedAt - a.member.thread.updatedAt);

const listed: Record<ChatGroup, boolean> = { waiting: true, ready: true, running: true, queued: true, idle: false, done: false };

export const staysListed = (thread: ThreadView, state: CrewState) => listed[chatGroup({ thread, state })];
