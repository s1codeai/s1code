import { View } from "nsh";
import { t } from "nsh/i18n";
import type { ActionResult, ThreadView, WorktreeRecovery, WorktreeSetup as SetupStage } from "../../store/types";
import { cancelSetup, retrySetup, useLocalCheckout } from "../../store/worktrees";
import { Button } from "../../ui/Button";
import { Txt } from "../../ui/Txt";
import { reportAsync } from "../../shared/feedback";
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
  const stopped = () => setup() === "cancelled" || setup() === "failed" || setup() === "sparsePatternsUnavailable";
  const act = (action: (thread: ThreadView) => Promise<ActionResult>) => () => {
    const thread = scope.thread();
    if (thread) reportAsync(action(thread));
  };
  return (
    <If when={setup()}>
      {(stage) => (
        <View class="flex-row flex-wrap items-center gap-2" testID={id("worktree-setup")}>
          <Txt tone="2" testID={id("worktree-setup-stage")}>{stageTexts[stage()]()}</Txt>
          <If
            when={stopped()}
            else={<Button testID={id("setup-cancel")} variant="outline" label={t("common.cancel")} disabled={stage() === "cancelling"} onPress={act(cancelSetup)} />}
          >
            <Button testID={id("setup-retry")} label={t("new.worktree.retry")} variant="outline" onPress={act(retrySetup)} />
            <Button testID={id("setup-local")} label={t("worktree.setup.local")} variant="outline" onPress={act(useLocalCheckout)} />
          </If>
        </View>
      )}
    </If>
  );
}
