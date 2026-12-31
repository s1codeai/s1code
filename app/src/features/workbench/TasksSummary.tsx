import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { mainFeed } from "../../store/feed";
import { currentThread } from "../../store/selection";
import { threadKey } from "../../store/session";
import type { ItemView, ThreadView } from "../../store/types";
import { Txt } from "../../ui/Txt";
import { PlanList } from "../thread/Steps";
import { SummaryBody, SummaryLine, SummaryPlacement } from "./DetailsParts";

const currentPlan = computed(() => {
  const value = mainFeed.itemIdsOfKind("plan").at(-1);
  const plan = value === undefined ? undefined : mainFeed.item(value);
  return plan?.entries.length ? plan : undefined;
});

export function latestPlan(thread: ThreadView): ItemView | undefined {
  const current = currentThread();
  return current && threadKey(current) === threadKey(thread) ? currentPlan() : undefined;
}

export function tasksNote(thread: ThreadView): string | undefined {
  const entries = latestPlan(thread)?.entries;
  if (!entries) return undefined;
  const done = entries.filter((entry) => entry.status === "completed").length;
  return t("tools.taskProgress", { done, total: entries.length });
}

export function TasksSummary(props: { thread: ThreadView }) {
  return (
    <SummaryBody testID="tasks-summary">
      <If when={latestPlan(props.thread)} else={
        <SummaryLine><Txt size="small" tone="3" lines={2}>{t("tools.noTasks")}</Txt></SummaryLine>
      }>
        {(plan) => <View class="pb-1.5 pr-2 pt-1" classList={{ "pl-2": SummaryPlacement() === "card", "pl-8": SummaryPlacement() === "inline" }}><PlanList value={plan()} /></View>}
      </If>
    </SummaryBody>
  );
}
