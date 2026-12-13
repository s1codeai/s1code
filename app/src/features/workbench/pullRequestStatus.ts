import { signal } from "nsh";
import { t } from "nsh/i18n";
import { openPullRequest } from "../../shared/panes";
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

type Focus = { label: string; tab: PullRequestPanelTab; tone: "destructive" | "warning" | "3" };
const checks = (state: string) => t("forge.checkSummary", { state });
const labels: Record<PullRequestFocus, () => Focus> = {
  merged: () => ({ label: t("pr.merged"), tab: "description", tone: "3" }),
  closed: () => ({ label: t("pr.closed"), tab: "description", tone: "3" }),
  queued: () => ({ label: t("pr.queued"), tab: "description", tone: "3" }),
  conflicts: () => ({ label: t("pr.conflicts"), tab: "changes", tone: "destructive" }),
  actionRequired: () => ({ label: checks(t("pr.actionRequired")), tab: "checks", tone: "warning" }),
  failing: () => ({ label: checks(t("pr.failing")), tab: "checks", tone: "destructive" }),
  cancelled: () => ({ label: checks(t("pr.cancelled")), tab: "checks", tone: "warning" }),
  changesRequested: () => ({ label: t("pr.changesRequested"), tab: "reviews", tone: "warning" }),
  draft: () => ({ label: t("pr.draft"), tab: "description", tone: "3" }),
  pending: () => ({ label: checks(t("pr.pending")), tab: "checks", tone: "3" }),
  incomplete: () => ({ label: t("pr.checksIncomplete"), tab: "checks", tone: "warning" }),
  reviewRequired: () => ({ label: t("pr.reviewRequired"), tab: "reviews", tone: "3" }),
  noChecks: () => ({ label: t("pr.noChecks"), tab: "checks", tone: "3" }),
  unverifiedChecks: () => ({ label: t("pr.checksUnverified"), tab: "checks", tone: "warning" }),
  noReview: () => ({ label: t("pr.noReviewDecision"), tab: "reviews", tone: "3" }),
  verifyMerge: () => ({ label: t("pr.verifyMerge"), tab: "description", tone: "3" }),
  noMethod: () => ({ label: t("pr.noMethod"), tab: "description", tone: "3" }),
  ready: () => ({ label: checks(t("pr.passing")), tab: "checks", tone: "3" }),
};

export function pullRequestFocus(pr: Pick<PullRequestView, "focus" | "checksState">): Focus {
  if (pr.focus === "ready" && pr.checksState && pr.checksState !== "passing") {
    const state = [t("pr.optionalCheck"), checksStateLabel[pr.checksState]()].join(" · ");
    return { label: checks(state), tab: "checks", tone: "warning" };
  }
  return pr.focus ? labels[pr.focus]() : { label: t("pr.unknown"), tab: "description", tone: "3" };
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
  return panel.reasons.map((reason) => labels[reason]().label).join(" · ");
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
