import { View } from "nsh";
import { t } from "nsh/i18n";
import type { ActionResult, ThreadView, WorktreeRecovery, WorktreeSetup as SetupStage } from "../../store/types";
import { cancelSetup, retrySetup, useLocalCheckout } from "../../store/worktrees";
import { Button } from "../../ui/Button";
import { Txt } from "../../ui/Txt";
import { Shimmer } from "../../ui/motion";
import type { Tone } from "../../ui/styles";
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
  const tone = (stage: SetupStage): Tone => (stage === "failed" || stage === "sparsePatternsUnavailable" ? "warning" : "3");
  return (
    <If when={setup()}>
      {(stage) => (
        <View class="-mr-2 min-h-6 max-w-full flex-row flex-wrap items-center justify-end gap-1.5 self-end" testID={id("worktree-setup")}>
          <Shimmer active={!stopped()} value={stage()} class="min-w-0 shrink"
            glow={<Txt size="small" tone="1" lines={1} shrink>{stageTexts[stage()]()}</Txt>}>
            <Txt size="small" tone={tone(stage())} lines={1} shrink testID={id("worktree-setup-stage")}>{stageTexts[stage()]()}</Txt>
          </Shimmer>
          <If
            when={stopped()}
            else={<Button size="small" testID={id("setup-cancel")} label={t("common.cancel")} disabled={stage() === "cancelling"} onPress={act(cancelSetup)} />}
          >
            <Button size="small" testID={id("setup-retry")} label={t("new.worktree.retry")} onPress={act(retrySetup)} />
            <Button size="small" testID={id("setup-local")} label={t("worktree.setup.local")} onPress={act(useLocalCheckout)} />
          </If>
        </View>
      )}
    </If>
  );
}
