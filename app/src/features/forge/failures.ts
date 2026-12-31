import { t } from "nsh/i18n";
import { formatClock } from "../../i18n/format";
import type { ForgeListFailureReason, ForgeListView, ForgeTargetView, PullRequestPanelLoad, ReviewWriteResult } from "../../store/types";

const failedLabels: Record<ForgeListFailureReason, () => string> = {
  missingTool: () => t("prThread.missingTool"),
  unauthenticated: () => t("forge.signInDetail"),
  forbidden: () => t("forge.forbidden"),
  notFound: () => t("forge.notFound"),
  rateLimited: () => t("issue.rateLimited"),
  unreachable: () => t("forge.unreachable"),
  invalid: () => t("forge.invalidResponse"),
};

const DAY = 86_400_000;

const resumesAt = (time: number, now: number) => formatClock(time, "24h", time - now < DAY ? time : now);

export function pausedUntil(time: number, scope: string, now = Date.now()) {
  return t("review.paused", { time: resumesAt(time, now), scope });
}

export function listFailure(failure: ForgeListView["failures"][number]) {
  if (failure.retryAt) return pausedUntil(failure.retryAt, failure.repository.host);
  return failedLabels[failure.reason]();
}

export function failureMessage(failure: PullRequestPanelLoad, target: Pick<ForgeTargetView, "host" | "repository" | "number">) {
  if (failure.retryAt) return pausedUntil(failure.retryAt, target.host);
  if (failure.reason === "notFound" || failure.error === "notFound") {
    return t("review.notFound", { number: target.number, repository: target.repository });
  }
  return failure.reason ? failedLabels[failure.reason]() : t("pr.loadFailed");
}


export function writeFailure(failure: ReviewWriteResult, target?: ForgeTargetView) {
  if (failure.retryAt) return t("pr.rateLimitedUntil", { time: resumesAt(failure.retryAt, Date.now()) });
  if (failure.failure === "forbidden" || failure.error === "insufficientScope") return t("pr.noWriteAccess");
  if (failure.failure === "unauthenticated") return t("forge.signInDetail");
  if (target && (failure.failure === "notFound" || failure.error === "notFound")) {
    return t("review.notFound", { number: target.number, repository: target.repository });
  }
  return failure.failure ? failedLabels[failure.failure]() : t("pr.actionFailed");
}
