import { View } from "nsh";
import { task } from "../../lib/reactive";
import { t } from "nsh/i18n";
import { isLive } from "../../store/session";
import { Button } from "../../ui/Button";
import { reportAsync } from "../../shared/feedback";
import { ResultContext } from "../../ui/Result";
import { Markdown } from "../../ui/Markdown";
import { panel } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { threadImageResolver } from "./images";
import { remoteLinks } from "./WebLinks";
import { openLink } from "./open";
import { scopedTestId, ThreadScopeContext } from "./scope";

export function PlanCard(props: { itemId: string }) {
  const scope = ThreadScopeContext();
  const host = ResultContext();
  const value = () => scope.item(props.itemId);
  const canImplement = () => {
    const thread = scope.thread();
    return isLive() && thread && !thread.archived && !thread.busy && scope.turns().at(-1)?.turnId === value()?.turnId;
  };
  const implement = task(() => reportAsync(scope.implementPlan(t("plan.implementPrompt"))));
  return (
    <View testID={scopedTestId(scope, `plan-${props.itemId}`)} class={`w-full gap-2 px-3 py-3 ${panel}`}>
      <Txt size="small" tone="3" weight="medium">
        {t("plan.proposed")}
      </Txt>
      <Markdown text={value()?.text ?? ""} hostLinks={remoteLinks(scope.selection())} streaming={value()?.status === "running"} onLinkPress={(url, modifiers) => openLink(url, modifiers, scope.thread(), host)} resolveImage={threadImageResolver(scope.envId(), scope.threadId())} />
      <If when={canImplement()}>
        <View class="self-start"><Button testID={scopedTestId(scope, "implement-plan")} label={t("plan.implement")} disabled={implement.busy()} onPress={() => void implement()} /></View>
      </If>
    </View>
  );
}
