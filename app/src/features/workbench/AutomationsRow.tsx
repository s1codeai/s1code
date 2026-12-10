import { View } from "nsh";
import { t } from "nsh/i18n";
import { task as reactiveTask } from "../../lib/reactive";
import { runScheduledTaskNow, setScheduledTaskEnabled } from "../../store/schedules";
import { isOnline, scheduledTasksForThread } from "../../store/session";
import type { ScheduledTaskView, ThreadView } from "../../store/types";
import { MenuItem } from "../../ui/Menu";
import { showToast } from "../../ui/Toast";
import { Txt } from "../../ui/Txt";
import { report } from "../../shared/feedback";
import { lastRunSummary, nextRunText, runNowErrorText, runStatusTone, scheduleSummary } from "../automations/format";
import { openAutomations } from "../settings/navigation";
import { Divider, MetaRow, SplitRow } from "./DetailsParts";

function AutomationTaskRow(props: { thread: ThreadView; task: ScheduledTaskView }) {
  const entry = () => props.task;
  const online = () => isOnline(props.thread.envId);
  const runNow = reactiveTask(async () => {
    const result = await runScheduledTaskNow(entry());
    if (!result.ok) {
      showToast(() => runNowErrorText(result), { tone: "error" });
      return;
    }
    showToast(() => t("automations.runStarted"), { tone: "success" });
  });
  const toggleEnabled = reactiveTask(async () => {
    const result = await setScheduledTaskEnabled(entry(), !entry().enabled);
    report(result);
  });
  const busy = () => runNow.busy() || toggleEnabled.busy();
  const last = () => lastRunSummary(entry());
  const statusTone = () => {
    const status = entry().lastStatus;
    return status ? runStatusTone[status] : "3";
  };

  return (
    <View testID={`details-automation-row-${entry().taskId}`} class="w-full">
      <SplitRow
        icon="zap"
        label={entry().title}
        note={scheduleSummary(entry())}
        tooltip={scheduleSummary(entry())}
        accessibilityLabel={t("automations.openInSettings")}
        testID={`details-automation-${entry().taskId}`}
        menuLabel={t("automations.actions")}
        menuTestID={`details-automation-${entry().taskId}-menu`}
        triggerTestID={`details-automation-${entry().taskId}-more`}
        busy={runNow.busy()}
        detail={<Txt size="small" tone="3" lines={1}>{nextRunText(entry())}</Txt>}
        onPress={() => openAutomations(props.thread.envId, { taskId: entry().taskId, threadId: props.thread.threadId })}
      >
        <MenuItem
          testID={`details-automation-${entry().taskId}-run`}
          icon="zap"
          label={t("automations.runNow")}
          disabled={!online() || busy()}
          onSelect={() => void runNow()}
        />
        <MenuItem
          testID={`details-automation-${entry().taskId}-toggle`}
          icon={entry().enabled ? "pending" : "check-circle"}
          label={entry().enabled ? t("automations.pause") : t("automations.resume")}
          disabled={!online() || busy()}
          onSelect={() => void toggleEnabled()}
        />
        <MenuItem
          testID={`details-automation-${entry().taskId}-open`}
          icon="arrow-right"
          label={t("automations.openInSettings")}
          onSelect={() => openAutomations(props.thread.envId, { taskId: entry().taskId, threadId: props.thread.threadId })}
        />
      </SplitRow>
      <If when={last()}>
        {(summary) => (
          <MetaRow
            text={summary()}
            tone={statusTone()}
            testID={`details-automation-${entry().taskId}-status`}
          />
        )}
      </If>
    </View>
  );
}

export function AutomationsRow(props: { thread: ThreadView }) {
  const tasks = () => scheduledTasksForThread(props.thread);
  return (
    <If when={tasks().length > 0}>
      <Divider />
      <View testID="details-automations" class="w-full">
        <Each of={tasks()} key={(entry) => entry.taskId}>
          {(entry) => <AutomationTaskRow thread={props.thread} task={entry()} />}
        </Each>
      </View>
    </If>
  );
}
