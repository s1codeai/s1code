import { computed, signal } from "nsh";
import { t } from "nsh/i18n";
import { joinDots } from "../../i18n/format";
import { task } from "../../lib/reactive";
import { isDone } from "../../store/session";
import type { PullRequestView, ThreadView } from "../../store/types";
import { reviewConfirmation } from "../forge/confirmation";
import { markDoneWithUndo } from "../shell/done";
import { createPullCleanup } from "./pullCleanup";
import { pullRequestKey } from "./pullRequestStatus";
import type { PullStep } from "./pullStep";

type Stage = "branch" | "worktree";

const stageLabels: Record<Stage, () => string> = {
  branch: () => t("tools.wrap.deletingBranch"),
  worktree: () => t("tools.wrap.cleaningWorktree"),
};

export function createWrapUp(props: { thread: ThreadView; pr: PullRequestView }, step: PullStep) {
  const tidy = createPullCleanup(props, step);
  const confirm = reviewConfirmation<true>(computed(() => pullRequestKey(props.thread, props.pr)), true);
  const stage = signal<Stage | null>(null);
  const failure = signal<string | null>(null);
  const parts = () => joinDots([
    tidy.branchLeft() ? t("tools.wrap.branch") : "",
    tidy.worktreeLeft() ? t("tools.wrap.worktree") : "",
    t("tools.wrap.done"),
  ].filter(Boolean));
  const run = task(async () => {
    failure.set(null);
    try {
      if (tidy.branchLeft()) {
        stage.set("branch");
        await tidy.deleteBranch();
        if (!tidy.deleted()) return failure.set(tidy.kept() ?? t("pr.resultUnknown"));
      }
      if (tidy.worktreeLeft()) {
        stage.set("worktree");
        await tidy.cleanWorktree();
        if (tidy.recovered() === null) return failure.set(tidy.refused() ?? t("worktree.operationFailed"));
      }
      markDoneWithUndo(props.thread);
    } finally {
      stage.set(null);
    }
  });
  const offered = () => step.current().state === "merged" && step.writable() && !isDone(props.thread) && !props.thread.busy
    && props.thread.gitStatus?.pr?.url === props.pr.url && props.thread.gitStatus.dirtyFiles === 0;
  return {
    offered,
    parts,
    tidy,
    confirm,
    run,
    failure: () => failure(),
    running: () => {
      const current = stage();
      return current ? stageLabels[current]() : undefined;
    },
    leftovers: () => tidy.branchLeft() || tidy.worktreeLeft(),
    press: () => {
      if (!confirm.value()) return confirm.arm(true);
      if (!confirm.settled()) return;
      confirm.clear();
      void run();
    },
  };
}

export type WrapUp = ReturnType<typeof createWrapUp>;
