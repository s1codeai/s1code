import { View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import type { LaunchProblem } from "../../store/launches";
import { Button } from "../../ui/Button";
import { Txt } from "../../ui/Txt";

export function LaunchFailure(props: {
  problem: LaunchProblem;
  disabled?: boolean;
  onRetry: () => void;
  onUseLocalBase: () => void;
  children?: JSX.Element;
}) {
  return (
    <View class="gap-1" testID="new-launch-error">
      <Txt size="small" tone="warning">{props.problem.text}</Txt>
      <If when={props.problem.detail}>{(detail) => <Txt size="code" tone="3">{detail()}</Txt>}</If>
      <View class="-ml-2.5 flex-row flex-wrap items-center">
        <Button label={t("new.worktree.retry")} disabled={props.disabled === true || props.problem.uncertain === true} onPress={props.onRetry} />
        <If when={props.problem.localFallback}>
          <Button testID="new-worktree-use-local-base" label={t("new.worktree.useLocalBase")} disabled={props.disabled === true} onPress={props.onUseLocalBase} />
        </If>
        {props.children}
      </View>
    </View>
  );
}
