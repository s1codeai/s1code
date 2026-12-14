import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { mainFeed } from "../../store/feed";
import { currentThread } from "../../store/selection";
import { threadKey } from "../../store/session";
import type { ItemView, ThreadView } from "../../store/types";
import { Txt } from "../../ui/Txt";
import { PlanList } from "../thread/Steps";
import { SummaryBody, SummaryLine } from "./DetailsParts";

const currentPlan = computed(() => {
  const value = mainFeed.itemIds().findLast((id) => mainFeed.itemForRowLayout(id)?.kind === "plan");
  const plan = value === undefined ? undefined : mainFeed.itemForRowLayout(value);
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
        {(plan) => <View class="px-2 pb-1.5 pt-1"><PlanList value={plan()} /></View>}
      </If>
    </SummaryBody>
  );
}
