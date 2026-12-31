import { t } from "nsh/i18n";
import { sustained, task } from "../../lib/reactive";
import type { ActionResult, ThreadView, WorktreeRecovery, WorktreeSetup as SetupStage } from "../../store/types";
import { cancelSetup, retrySetup, useLocalCheckout } from "../../store/worktrees";
import { Button } from "../../ui/Button";
import { reportAsync } from "../../shared/feedback";
import { MessageStatus, StageText } from "./MessageStatus";
import { scopedTestId, ThreadScopeContext } from "./scope";

export const stageTexts: Record<SetupStage, () => string> = {
  fetchingBase: () => t("worktree.setup.fetching"),
  creating: () => t("new.worktree.creating"),
  submodules: () => t("worktree.setup.submodules"),
  naming: () => t("worktree.setup.naming"),
  cancelling: () => t("worktree.setup.cancelling"),
  cancelled: () => t("worktree.setup.cancelled"),
  failed: () => t("worktree.setup.failed"),
  sparsePatternsUnavailable: () => t("worktree.setup.sparsePatternsUnavailable"),
};

const PASSING_STAGE_MS = 2000;

const stages: Record<SetupStage, { passing: boolean; stopped: boolean; warns: boolean }> = {
  fetchingBase: { passing: true, stopped: false, warns: false },
  creating: { passing: false, stopped: false, warns: false },
  submodules: { passing: true, stopped: false, warns: false },
  naming: { passing: true, stopped: false, warns: false },
  cancelling: { passing: false, stopped: false, warns: false },
  cancelled: { passing: false, stopped: true, warns: false },
  failed: { passing: false, stopped: true, warns: true },
  sparsePatternsUnavailable: { passing: false, stopped: true, warns: true },
};

export const worktreeMessages: Record<WorktreeRecovery, () => string> = {
  missing: () => t("thread.worktreeUnavailable"),
  restoring: () => t("thread.worktreeRestoring"),
  restorable: () => t("thread.worktreeRestorable"),
  branchInUse: () => t("thread.worktreeBranchInUse"),
  failed: () => t("thread.worktreeRestoreFailed"),
};

export function WorktreeSetup() {
  const scope = ThreadScopeContext();
  const setup = () => scope.thread()?.worktreeSetup;
  const id = (name: string) => scopedTestId(scope, name);
  const traits = () => {
    const stage = setup();
    return stage && stages[stage];
  };
  const stopped = () => traits()?.stopped === true;
  const slow = sustained(() => traits()?.passing === true, PASSING_STAGE_MS);
  const text = (stage: SetupStage) => stageTexts[stages[stage].passing && !slow() ? "creating" : stage]();
  const act = (action: (thread: ThreadView) => Promise<ActionResult>) => {
    const run = task(async () => {
      const thread = scope.thread();
      if (thread) await reportAsync(action(thread));
    });
    return { busy: run.busy, press: () => void run() };
  };
  const cancel = act(cancelSetup);
  const retry = act(retrySetup);
  const local = act(useLocalCheckout);
  return (
    <If when={setup()}>
      {(stage) => (
        <MessageStatus actions testID={id("worktree-setup")}>
          <StageText live={!stopped()} text={text(stage())} tone={traits()?.warns ? "warning" : "3"} testID={id("worktree-setup-stage")} />
          <If
            when={stopped()}
            else={<Button size="small" testID={id("setup-cancel")} label={t("common.cancel")} busy={cancel.busy() || stage() === "cancelling"} disabled={stage() === "cancelling"} onPress={cancel.press} />}
          >
            <Button size="small" testID={id("setup-retry")} label={t("new.worktree.retry")} busy={retry.busy()} disabled={local.busy()} onPress={retry.press} />
            <Button size="small" testID={id("setup-local")} label={t("worktree.setup.local")} busy={local.busy()} disabled={retry.busy()} onPress={local.press} />
          </If>
        </MessageStatus>
      )}
    </If>
  );
}
