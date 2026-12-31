import { computed, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { mainFeed } from "../../store/feed";
import { currentThread } from "../../store/selection";
import { threadKey } from "../../store/session";
import type { ItemView, ThreadView } from "../../store/types";
import { Txt } from "../../ui/Txt";
import { SkeletonRows } from "../../ui/Skeleton";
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

function TaskArea(props: { children: JSX.Element }) {
  const placement = SummaryPlacement();
  return <View class="pb-1.5 pr-2 pt-1" classList={{ "pl-2": placement === "card", "pl-8": placement === "inline" }}>{props.children}</View>;
}

export function TasksSummary(props: { thread: ThreadView }) {
  return (
    <SummaryBody testID="tasks-summary">
      <If when={latestPlan(props.thread)} else={
        <If when={mainFeed.loading()} else={<SummaryLine><Txt size="small" tone="3" lines={2}>{t("tools.noTasks")}</Txt></SummaryLine>}>
          <TaskArea><SkeletonRows look="line" count={3} label={t("thread.loading")} testID="tasks-loading" /></TaskArea>
        </If>
      }>
        {(plan) => <TaskArea><PlanList value={plan()} /></TaskArea>}
      </If>
    </SummaryBody>
  );
}
