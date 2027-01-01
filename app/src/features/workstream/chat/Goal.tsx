import { View } from "nsh";
import { t } from "nsh/i18n";
import { chatColumn } from "../../../ui/appearance";
import { readingGutter } from "../../../ui/layout";
import { corner } from "../../../ui/control";
import { Tip } from "../../../ui/Tip";
import { Txt } from "../../../ui/Txt";
import { scopedTestId, ThreadScopeContext } from "../../thread/scope";

export function GoalSaved(props: { itemId: string }) {
  const scope = ThreadScopeContext();
  const goal = () => scope.item(props.itemId)?.target;
  return (
    <View class="w-full items-center" testID={scopedTestId(scope, "goal-saved")}>
      <Txt size="small" tone="4" shrink>{goal() ? t("workstream.goalSaved", { goal: goal() ?? "" }) : t("workstream.goalCleared")}</Txt>
    </View>
  );
}

export function GoalLine(props: { goal: string }) {
  return (
    <View class={`w-full items-center self-center pb-3 ${readingGutter}`} style={{ maxWidth: chatColumn() }}>
      <View testID="project-goal" class={`max-w-full flex-row items-center gap-2 bg-surface-2 px-3 py-1 ${corner.round}`} tooltip={<Tip label={props.goal} maxWidth={420} placement="bottom" />}>
        <Txt size="small" tone="4">{t("workstream.goal")}</Txt>
        <Txt size="small" tone="2" lines={1} shrink>{props.goal}</Txt>
      </View>
    </View>
  );
}
