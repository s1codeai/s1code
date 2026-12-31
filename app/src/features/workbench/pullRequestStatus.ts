import { signal } from "nsh";
import { t } from "nsh/i18n";
import { openPullRequest } from "../../shared/panes";
import type { IconName } from "../../ui/icons";
import { threadKey } from "../../store/session";
import type {
  PullRequestChecksState, PullRequestFocus, PullRequestPanelTab, PullRequestPanelView,
  PullRequestReviewDecision, PullRequestView, ThreadRef,
} from "../../store/types";

export const checksStateLabel: Record<PullRequestChecksState, () => string> = {
  passing: () => t("pr.passing"),
  failing: () => t("pr.failing"),
  pending: () => t("pr.pending"),
};

export const reviewDecisionLabels: Record<PullRequestReviewDecision, () => string> = {
  approved: () => t("pr.approved"),
  changesRequested: () => t("pr.changesRequested"),
  reviewRequired: () => t("pr.reviewRequired"),
};

type Focus = { label: string; tab: PullRequestPanelTab; icon: IconName; tone: "destructive" | "warning" | "3" };
const checks = (state: string) => t("forge.checkSummary", { state });
const labels: Record<PullRequestFocus, () => Focus> = {
  merged: () => ({ icon: "merged", label: t("pr.merged"), tab: "description", tone: "3" }),
  closed: () => ({ icon: "stop", label: t("pr.closed"), tab: "description", tone: "3" }),
  queued: () => ({ icon: "history", label: t("pr.queued"), tab: "description", tone: "3" }),
  conflicts: () => ({ icon: "alert-circle", label: t("pr.conflicts"), tab: "changes", tone: "destructive" }),
  actionRequired: () => ({ icon: "alert-circle", label: checks(t("pr.actionRequired")), tab: "checks", tone: "warning" }),
  failing: () => ({ icon: "alert-circle", label: checks(t("pr.failing")), tab: "checks", tone: "destructive" }),
  cancelled: () => ({ icon: "stop", label: checks(t("pr.cancelled")), tab: "checks", tone: "warning" }),
  changesRequested: () => ({ icon: "alert-circle", label: t("pr.changesRequested"), tab: "reviews", tone: "warning" }),
  draft: () => ({ icon: "pull-request", label: t("pr.draft"), tab: "description", tone: "3" }),
  pending: () => ({ icon: "pending", label: checks(t("pr.pending")), tab: "checks", tone: "3" }),
  incomplete: () => ({ icon: "alert-circle", label: t("pr.checksIncomplete"), tab: "checks", tone: "warning" }),
  reviewRequired: () => ({ icon: "person", label: t("pr.reviewRequired"), tab: "reviews", tone: "3" }),
  behind: () => ({ icon: "alert-circle", label: t("pr.behind"), tab: "description", tone: "warning" }),
  noChecks: () => ({ icon: "info", label: t("pr.noChecks"), tab: "checks", tone: "3" }),
  unverifiedChecks: () => ({ icon: "alert-circle", label: t("pr.checksUnverified"), tab: "checks", tone: "warning" }),
  noReview: () => ({ icon: "person", label: t("pr.noReviewDecision"), tab: "reviews", tone: "3" }),
  verifyMerge: () => ({ icon: "alert-circle", label: t("pr.blockedRules"), tab: "description", tone: "3" }),
  noMethod: () => ({ icon: "alert-circle", label: t("pr.noMethod"), tab: "description", tone: "3" }),
  ready: () => ({ icon: "check-circle", label: t("pr.readyToMerge"), tab: "checks", tone: "3" }),
};

export function pullRequestFocus(pr: Pick<PullRequestView, "focus" | "checksState">): Focus {
  if (pr.focus === "ready" && pr.checksState && pr.checksState !== "passing") {
    return { icon: "alert-circle", label: t("pr.optionalFailed"), tab: "checks", tone: "warning" };
  }
  return pr.focus ? labels[pr.focus]() : { icon: "info", label: t("pr.unknown"), tab: "description", tone: "3" };
}

const words: Record<PullRequestFocus, () => string> = {
  merged: () => t("pr.merged"),
  closed: () => t("pr.closed"),
  queued: () => t("tools.pr.queued"),
  conflicts: () => t("tools.pr.conflicts"),
  actionRequired: () => t("tools.pr.actionRequired"),
  failing: () => t("tools.pr.failing"),
  cancelled: () => t("tools.pr.cancelled"),
  changesRequested: () => t("tools.pr.changesRequested"),
  draft: () => t("pr.draft"),
  pending: () => t("tools.pr.pending"),
  incomplete: () => t("tools.pr.incomplete"),
  reviewRequired: () => t("tools.pr.reviewRequired"),
  behind: () => t("tools.pr.behind"),
  noChecks: () => t("pr.noChecks"),
  unverifiedChecks: () => t("tools.pr.unverified"),
  noReview: () => t("tools.pr.noReview"),
  verifyMerge: () => t("tools.pr.blocked"),
  noMethod: () => t("tools.pr.noMethod"),
  ready: () => t("tools.pr.ready"),
};

export function pullRequestWord(pr: Pick<PullRequestView, "focus" | "checksState">) {
  const { label, tone } = pullRequestFocus(pr);
  if (!pr.focus) return { text: label, tone };
  const optional = pr.focus === "ready" && tone === "warning";
  return { text: optional ? t("tools.pr.optionalFailed") : words[pr.focus](), tone, detail: label };
}

const paneLabels: Partial<Record<PullRequestFocus, () => string>> = {
  actionRequired: () => t("pr.workflowApproval"),
  failing: () => t("pr.checksFailed"),
  pending: () => t("pr.checksRunning"),
  cancelled: () => t("pr.checksCancelled"),
};

export function pullRequestPaneFocus(pr: Pick<PullRequestView, "focus" | "checksState">) {
  const reason = pullRequestFocus(pr);
  if (pr.focus === "merged") return { ...reason, tone: "merged" } as const;
  if (pr.focus === "ready" && reason.tone === "3") return { ...reason, tone: "success" } as const;
  return { ...reason, label: (pr.focus ? paneLabels[pr.focus]?.() : undefined) ?? reason.label };
}

export function mergeReasons(panel: PullRequestPanelView): string[] {
  if (panel.state === "open" && panel.inMergeQueue) return [labels.queued().label];
  const vague = panel.focus === "noChecks" || panel.focus === "noReview" || panel.focus === "unverifiedChecks" || panel.focus === "verifyMerge";
  if (vague && !panel.mergeMethods.length) return [labels.noMethod().label];
  if (vague && (!panel.mergeability || panel.mergeability === "unknown")) return [t("pr.checkingMerge")];
  const reasons = panel.isDraft ? ["draft" as const, ...panel.reasons.filter((reason) => reason !== "draft")] : panel.reasons;
  return reasons.map((focus) => pullRequestPaneFocus({ focus, checksState: panel.checksState }).label);
}

export function pullRequestStatus(pr: PullRequestView | PullRequestPanelView) {
  if (pr.state === "merged" || pr.state === "closed") return pullRequestFocus(pr).label;
  const snapshot = pr.focus ? [pr.focus] : [];
  const statuses = "reasons" in pr ? pr.reasons : snapshot;
  const checkStatus = statuses.find((status) => labels[status]().tab === "checks");
  const state = pr.checksState ? checks(checksStateLabel[pr.checksState]()) : t("pr.noChecks");
  const skipped = "checks" in pr ? pr.checks.filter((check) => check.status === "skipped").length : 0;
  const status = checkStatus ? pullRequestFocus({ focus: checkStatus, checksState: pr.checksState }).label : state;
  const summary = skipped && "checks" in pr ? t("review.skippedCount", {
    passed: pr.checks.filter((check) => check.status === "success").length, total: pr.checks.length, skipped,
  }) : status;
  const review = pr.reviewDecision ? reviewDecisionLabels[pr.reviewDecision]() : t("pr.noReviewDecision");
  return [summary, review].join(" · ");
}

export function pullRequestReasons(panel: PullRequestPanelView) {
  return pullRequestFocus(panel).label;
}

type Section = PullRequestPanelTab | "guide";
const sections = signal(new Map<string, Section>());
export const pullRequestKey = (thread: ThreadRef, pr: PullRequestView) => JSON.stringify([threadKey(thread), pr.url]);
export const sectionOf = (key: string) => sections().get(key) ?? "description";

export function selectSection(key: string, tab: Section) {
  sections.update((saved) => {
    const next = new Map(saved);
    next.delete(key);
    next.set(key, tab);
    return new Map([...next].slice(-100));
  });
}

export function openPullRequestAt(thread: ThreadRef, pr: PullRequestView, tab: PullRequestPanelTab) {
  selectSection(pullRequestKey(thread, pr), tab);
  openPullRequest(thread, pr);
}
