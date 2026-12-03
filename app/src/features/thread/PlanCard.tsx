import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { source } from "../../store/client";
import { Button } from "../../ui/Button";
import { reportAsync } from "../shell/feedback";
import { Markdown } from "../../ui/Markdown";
import { Txt } from "../../ui/Txt";
import { openLink } from "./open";
import { scopedTestId, ThreadScopeContext } from "./scope";

export function PlanCard(props: { itemId: string }) {
  const scope = ThreadScopeContext();
  const value = () => scope.item(props.itemId);
  const sending = signal(false);
  const canImplement = () => {
    const thread = scope.thread();
    return source() === "live" && thread && !thread.archived && !thread.busy && scope.turns().at(-1)?.turnId === value()?.turnId;
  };
  const run = () => {
    if (sending()) return;
    sending.set(true);
    reportAsync(scope.implementPlan(t("plan.implementPrompt")).finally(() => sending.set(false)));
  };
  return (
    <View testID={scopedTestId(scope, `plan-${props.itemId}`)} class="w-full gap-2 rounded-(--radius-card) border border-line-2 px-3 py-3">
      <Txt size="small" tone="3" weight="medium">
        {t("plan.proposed")}
      </Txt>
      <Markdown text={value()?.text ?? ""} streaming={value()?.status === "running"} onLinkPress={openLink} />
      <If when={canImplement()}>
        <View class="self-start"><Button testID={scopedTestId(scope, "implement-plan")} label={t("plan.implement")} disabled={sending()} onPress={run} /></View>
      </If>
    </View>
  );
}
