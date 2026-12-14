import { t } from "nsh/i18n";
import { formatClock } from "../../i18n/format";
import type { ForgeListFailureReason, ForgeListView, ForgeTargetView, PullRequestPanelLoad } from "../../store/types";

const failedLabels: Record<ForgeListFailureReason, () => string> = {
  missingTool: () => t("prThread.missingTool"),
  unauthenticated: () => t("forge.signInDetail"),
  forbidden: () => t("forge.forbidden"),
  notFound: () => t("forge.notFound"),
  rateLimited: () => t("issue.rateLimited"),
  unreachable: () => t("forge.unreachable"),
  invalid: () => t("forge.invalidResponse"),
};

export function pausedUntil(time: number, scope: string) {
  return t("review.paused", { time: formatClock(time, "24h"), scope });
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
