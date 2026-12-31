import { t } from "nsh/i18n";
import { failureText } from "../../shared/failures";
import type { FailureCode, PullRequestThreadFailure } from "../../store/types";

const errors: Record<PullRequestThreadFailure, () => string> = {
  invalidReference: () => t("prThread.invalid"),
  wrongRepository: () => t("prThread.wrongRepository"),
  trackedChanges: () => t("prThread.trackedChanges"),
  branchInUse: () => t("prThread.branchInUse"),
  headUnavailable: () => t("prThread.headUnavailable"),
  missingTool: () => t("prThread.missingTool"),
  unauthenticated: () => t("prThread.unauthenticated"),
};

export function checkoutFailure(result: { reason?: PullRequestThreadFailure | null; error?: FailureCode | null }) {
  return result.reason ? errors[result.reason]() : failureText(result.error);
}
