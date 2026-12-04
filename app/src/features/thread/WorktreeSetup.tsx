import { View } from "nsh";
import { t } from "nsh/i18n";
import { cancelSetup, retrySetup, useLocalCheckout } from "../../store/worktrees";
import { Button } from "../../ui/Button";
import { Txt } from "../../ui/Txt";
import { reportAsync } from "../shell/feedback";
import { scopedTestId, type ThreadScope } from "./scope";

export function WorktreeSetup(props: { scope: ThreadScope }) {
  const scope = props.scope;
  const setup = () => scope.thread()?.worktreeSetup;
  const id = (name: string) => scopedTestId(scope, name);
  const stopped = () => setup() === "cancelled" || setup() === "failed";
  return (
    <If when={setup()}>
      {(stage) => <View class="flex-row flex-wrap items-center gap-2" testID={id("worktree-setup")}>
        <Txt tone="2" testID={id("worktree-setup-stage")}>{{
          fetchingBase: t("worktree.setup.fetching"),
          creating: t("new.worktree.creating"),
          naming: t("worktree.setup.naming"),
          cancelling: t("worktree.setup.cancelling"),
          cancelled: t("worktree.setup.cancelled"),
          failed: t("worktree.setup.failed"),
        }[stage()]}</Txt>
        <If when={stopped()} else={<Button testID={id("setup-cancel")} variant="outline" label={t("common.cancel")}
          disabled={stage() === "cancelling"} onPress={() => { const thread = scope.thread(); if (thread) reportAsync(cancelSetup(thread)); }} />}>
          <Button testID={id("setup-retry")} label={t("new.worktree.retry")} variant="outline" onPress={() => { const thread = scope.thread(); if (thread) reportAsync(retrySetup(thread)); }} />
          <Button testID={id("setup-local")} label={t("worktree.setup.local")} variant="outline" onPress={() => { const thread = scope.thread(); if (thread) reportAsync(useLocalCheckout(thread)); }} />
        </If>
      </View>}
    </If>
  );
}
