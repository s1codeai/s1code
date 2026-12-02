import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { currentThread, currentTurns, implementPlan, item, source } from "../../store/client";
import { Button } from "../../ui/Button";
import { reportAsync } from "../shell/feedback";
import { Markdown } from "../../ui/Markdown";
import { Txt } from "../../ui/Txt";
import { openLink } from "./open";

export function PlanCard(props: { itemId: string }) {
  const value = () => item(props.itemId);
  const sending = signal(false);
  const canImplement = () => {
    const thread = currentThread();
    return source() === "live" && thread && !thread.archived && !thread.busy && currentTurns().at(-1)?.turnId === value()?.turnId;
  };
  const run = () => {
    if (sending()) return;
    sending.set(true);
    reportAsync(implementPlan(t("plan.implementPrompt")).finally(() => sending.set(false)));
  };
  return (
    <View testID={`plan-${props.itemId}`} class="w-full gap-1.5 rounded-(--radius-card) border border-line-2 px-3 py-2.5">
      <Txt size="small" tone="3" weight="medium">
        {t("plan.proposed")}
      </Txt>
      <Markdown text={value()?.text ?? ""} streaming={value()?.status === "running"} onLinkPress={openLink} />
      <If when={canImplement()}>
        <View class="self-start"><Button testID="implement-plan" label={t("plan.implement")} disabled={sending()} onPress={run} /></View>
      </If>
    </View>
  );
}
