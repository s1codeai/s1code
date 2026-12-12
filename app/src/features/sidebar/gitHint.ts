import { t } from "nsh/i18n";
import { joinParts, tn } from "../../i18n/format";
import { shortPath } from "../../shared/names";
import type { PullRequestView, ThreadView } from "../../store/types";
import type { IconName } from "../../ui/icons";
import type { Tone } from "../../ui/styles";
import { prState } from "../thread/PullRequests";

export type PullRequestMarkState = { icon: Extract<IconName, "pull-request" | "merged">; tone: Tone; extra: number };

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

export function pullRequestMark(thread: ThreadView): PullRequestMarkState | null {
  const shown = threadPullRequests(thread).filter((pr) => pr.state !== "closed");
  if (shown.length === 0) return null;
  const extra = shown.length - 1;
  if (shown.every((pr) => pr.state === "merged")) return { icon: "merged", tone: "merged", extra };
  const ready = shown.some((pr) => pr.state === "open" && !pr.isDraft);
  return { icon: "pull-request", tone: ready ? "success" : "3", extra };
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
