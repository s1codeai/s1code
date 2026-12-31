import { signal } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../lib/reactive";
import { hasPermission } from "../../store/session";
import { pullRequestRunAction } from "../../store/forge";
import type { PullRequestView, ThreadView } from "../../store/types";
import { runReviewWrite } from "../forge/writes";
import { removeCheckout } from "../settings/worktreeProtection";
import type { PullStep } from "./pullStep";

export function createPullCleanup(props: { thread: ThreadView; pr: PullRequestView }, step: PullStep) {
  const deleted = signal(false);
  const kept = signal<string | null>(null);
  const refused = signal<string | null>(null);
  const recovered = signal<number | null>(null);
  const deleteBranch = task(async () => {
    const head = step.panel()?.headSha;
    if (!head) return;
    kept.set(null);
    const target = { ...props.pr, envId: props.thread.envId, projectId: props.thread.projectId };
    const result = await runReviewWrite(() => pullRequestRunAction(target, head, { action: "deleteBranch" }), target);
    if (result.kind === "ok") deleted.set(true);
    else kept.set(result.kind === "rejected" ? result.message : t("pr.resultUnknown"));
    step.reload();
  });
  const cleanWorktree = task(async () => {
    const path = props.thread.worktreePath;
    if (!path) return;
    refused.set(null);
    const result = await removeCheckout(path, props.thread.envId, true);
    if (result.ok) recovered.set(result.recoveredBytes);
    else refused.set(result.detail ?? t("worktree.operationFailed"));
  });
  return {
    deleted: () => deleted(),
    kept: () => kept(),
    refused: () => refused(),
    recovered: () => recovered(),
    deleteBranch,
    cleanWorktree,
    branchLeft: () => !deleted() && step.panel()?.permissions?.canDeleteBranch === true,
    worktreeLeft: () => Boolean(props.thread.worktreePath) && !props.thread.worktreeRemoved && recovered() === null
      && hasPermission(props.thread.envId, "maintain"),
  };
}
