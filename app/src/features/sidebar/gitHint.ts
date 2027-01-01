import { gitWorktreeOf } from "../../store/session";
import type { PullRequestView, ThreadView } from "../../store/types";

export type GitHintKind = "setup" | "problem" | "removed" | "pr" | "sync" | "dirty" | "files" | "clean" | "unknown";

export function checkoutMismatch(thread: ThreadView): boolean {
  return Boolean(thread.gitStatus && thread.branch && thread.gitStatus.branch !== thread.branch);
}

export function threadPullRequests(thread: ThreadView): PullRequestView[] {
  if (thread.pullRequests.length > 0) return thread.pullRequests;
  const onBranch = gitWorktreeOf(thread) && !checkoutMismatch(thread) ? thread.gitStatus?.pr : undefined;
  return onBranch?.state === "open" ? [onBranch] : [];
}

const landed = (pullRequests: PullRequestView[]) =>
  pullRequests.some((pr) => pr.state === "merged") && pullRequests.every((pr) => pr.state === "merged" || pr.state === "closed");

export function gitHintKind(thread: ThreadView): GitHintKind | null {
  const setup = thread.worktreeSetup;
  if (setup === "failed") return "problem";
  if (setup && setup !== "cancelled" && setup !== "sparsePatternsUnavailable") return "setup";
  if (gitWorktreeOf(thread) && checkoutMismatch(thread)) return "problem";
  const recovery = thread.worktreeRecovery;
  if (thread.worktreeRemoved || recovery) {
    const retired = !recovery || recovery === "missing" || recovery === "restorable";
    if (retired && landed(threadPullRequests(thread))) return "pr";
    if (recovery === "restoring") return "setup";
    return recovery === "restorable" ? "removed" : "problem";
  }
  const status = thread.gitStatus;
  const lines = status?.workingTree;
  if (lines && lines.insertions + lines.deletions > 0) return "dirty";
  if (status && status.dirtyFiles > 0) return "files";
  if (status && (status.ahead > 0 || status.behind > 0)) return "sync";
  if (threadPullRequests(thread).length > 0) return "pr";
  if (status) return "clean";
  return gitWorktreeOf(thread) || thread.branch ? "unknown" : null;
}
