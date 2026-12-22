import { t } from "nsh/i18n";
import { joinParts } from "../../i18n/format";
import { gitWorktreeOf } from "../../store/session";
import type { PullRequestView, ThreadView } from "../../store/types";
import type { Tone } from "../../ui/styles";
import { prState, pullRequestIcon, pullRequestTone } from "../thread/PullRequests";

export type PullRequestMarkState = { icon: ReturnType<typeof pullRequestIcon>; tone: Tone };

export type GitHintKind = "setup" | "problem" | "removed" | "pr" | "sync" | "dirty" | "files" | "clean" | "unknown";

type PullRequestBucket = "open" | "merged" | "closed";

export function checkoutMismatch(thread: ThreadView): boolean {
  return Boolean(thread.gitStatus && thread.branch && thread.gitStatus.branch !== thread.branch);
}

export function threadPullRequests(thread: ThreadView): PullRequestView[] {
  if (thread.pullRequests.length > 0) return thread.pullRequests;
  const onBranch = gitWorktreeOf(thread) && !checkoutMismatch(thread) ? thread.gitStatus?.pr : undefined;
  return onBranch?.state === "open" ? [onBranch] : [];
}

const markRank = (pr: PullRequestView): number => {
  if (pr.state === "closed") return 0;
  if (pr.state === "merged") return 1;
  return pr.state === "open" && !pr.isDraft ? 3 : 2;
};

export function pullRequestMark(thread: ThreadView): PullRequestMarkState | null {
  const linked = threadPullRequests(thread);
  const dominant = linked.reduce<PullRequestView | undefined>((best, pr) => (best && markRank(best) >= markRank(pr) ? best : pr), undefined);
  if (!dominant || dominant.state === "closed") return null;
  return { icon: pullRequestIcon(dominant), tone: pullRequestTone(dominant) };
}

const bucketLabels: Record<PullRequestBucket, (count: number) => string> = {
  open: (count) => t("sidebar.git.count.open", { count }),
  merged: (count) => t("sidebar.git.count.merged", { count }),
  closed: (count) => t("sidebar.git.count.closed", { count }),
};

export function pullRequestsLabel(pullRequests: PullRequestView[]): string {
  const [only] = pullRequests;
  if (pullRequests.length === 1 && only) return t("sidebar.git.pullRequest", { number: only.number, state: prState(only) });
  const counts: Record<PullRequestBucket, number> = { open: 0, merged: 0, closed: 0 };
  for (const pr of pullRequests) counts[pr.state ?? "open"] += 1;
  const states = (["open", "merged", "closed"] as const).filter((bucket) => counts[bucket] > 0).map((bucket) => bucketLabels[bucket](counts[bucket]));
  return t("sidebar.git.pullRequests", { count: pullRequests.length, states: joinParts(states) });
}

export function gitHintKind(thread: ThreadView): GitHintKind | null {
  const setup = thread.worktreeSetup;
  if (setup === "failed") return "problem";
  if (setup && setup !== "cancelled" && setup !== "sparsePatternsUnavailable") return "setup";
  if (gitWorktreeOf(thread) && checkoutMismatch(thread)) return "problem";
  const recovery = thread.worktreeRecovery;
  if (thread.worktreeRemoved || recovery) {
    const retired = !recovery || recovery === "missing" || recovery === "restorable";
    if (retired && pullRequestMark(thread)?.icon === "merged") return "pr";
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
