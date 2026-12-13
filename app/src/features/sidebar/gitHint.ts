import { t } from "nsh/i18n";
import { joinParts, tn } from "../../i18n/format";
import { shortPath } from "../../shared/names";
import type { PullRequestView, ThreadView } from "../../store/types";
import type { Tone } from "../../ui/styles";
import { prState, pullRequestIcon, pullRequestTone } from "../thread/PullRequests";

export type PullRequestMarkState = { icon: ReturnType<typeof pullRequestIcon>; tone: Tone; extra: number };

export type GitHintKind = "setup" | "problem" | "pr" | "ahead" | "dirty" | "clean";

type PullRequestBucket = "open" | "merged" | "closed";

export function checkoutMismatch(thread: ThreadView): boolean {
  return Boolean(thread.gitStatus && thread.branch && thread.gitStatus.branch !== thread.branch);
}

export function threadPullRequests(thread: ThreadView): PullRequestView[] {
  if (thread.pullRequests.length > 0) return thread.pullRequests;
  const onBranch = thread.worktreePath && !checkoutMismatch(thread) ? thread.gitStatus?.pr : undefined;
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
  return { icon: pullRequestIcon(dominant), tone: pullRequestTone(dominant), extra: linked.length - 1 };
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

function unpushed(thread: ThreadView): number {
  const status = thread.gitStatus;
  if (!status) return 0;
  if (status.hasUpstream) return status.ahead;
  const lines = status.branchChanges?.lines;
  return lines && lines.insertions + lines.deletions > 0 ? Math.max(status.ahead, 1) : 0;
}

export function gitHintKind(thread: ThreadView): GitHintKind | null {
  const setup = thread.worktreeSetup;
  if (setup && setup !== "failed" && setup !== "cancelled" && setup !== "sparsePatternsUnavailable") return "setup";
  if (thread.worktreeRecovery || setup === "failed" || (thread.worktreePath && checkoutMismatch(thread))) return "problem";
  if (threadPullRequests(thread).length > 0) return "pr";
  if (!thread.worktreePath) return null;
  if (unpushed(thread) > 0) return "ahead";
  if ((thread.gitStatus?.dirtyFiles ?? 0) > 0) return "dirty";
  return "clean";
}

export function gitHintLabel(thread: ThreadView, kind: GitHintKind, checkout: string): string {
  const labels: Record<GitHintKind, () => string> = {
    setup: () => t("sidebar.git.setup"),
    problem: () => checkout,
    pr: () => pullRequestsLabel(threadPullRequests(thread)),
    ahead: () => [tn("sidebar.git.ahead", unpushed(thread)), checkout].join(" · "),
    dirty: () => [tn("sidebar.git.dirty", thread.gitStatus?.dirtyFiles ?? 0), checkout].join(" · "),
    clean: () => t("sidebar.checkoutLocation", { checkout, path: shortPath(thread.worktreePath ?? "").split(/[\\/]/).slice(-3).join("/") }),
  };
  return labels[kind]();
}
