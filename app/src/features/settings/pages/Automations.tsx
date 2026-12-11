import { View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { task as reactiveTask } from "../../../lib/reactive";
import { askConfirm } from "../../../shared/confirm";
import { automationsSettingsFocus, clearAutomationsFocus, setSettingsOpen } from "../../../shared/dialogs";
import { report, reportAsync } from "../../../shared/feedback";
import { threadTitle, workspaceName } from "../../../shared/names";
import { deleteScheduledTask, runScheduledTaskNow, setScheduledTaskEnabled } from "../../../store/schedules";
import { openThread } from "../../../store/selection";
import { isOnline, projectIn, scheduledTasksIn, threadOf } from "../../../store/session";
import type { ScheduledTaskView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Icon } from "../../../ui/Icon";
import { IconButton } from "../../../ui/IconButton";
import { SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { Switch } from "../../../ui/Switch";
import { showToast } from "../../../ui/Toast";
import { Txt } from "../../../ui/Txt";
import { lastRunSummary, nextRunText, runNowErrorText, runStatusTone, scheduleSummary } from "../../automations/format";
import { settingsTarget } from "../../environments/target";
import { SettingsScopeSentence } from "../SettingsScopeSentence";
import { focusOnRequest, openAutomations } from "../navigation";
import { settingText } from "../rows";

const automationsPageEntry = settingText("settings.page.automations", {
  aliases: ["automations.hint", "automations.none"],
  keywords: ["schedule", "cron", "automation", "定时任务", "自动化"],
});

const taskEntry = (entry: ScheduledTaskView) =>
  settingText("automations.searchTask", {
    scope: entry.taskId,
    label: entry.title,
    keywords: [entry.title, entry.prompt, scheduleSummary(entry)],
    open: () => openAutomations(entry.envId, { taskId: entry.taskId }),
  });

export const automationsRows = () => [automationsPageEntry, ...scheduledTasksIn(settingsTarget()).map(taskEntry)];

function automationSlug(title: string): string {
  return title
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");
}

function AutomationRow(props: { task: ScheduledTaskView }) {
  const entry = () => props.task;
  const online = () => isOnline(entry().envId);
  const project = () => projectIn(entry().envId, entry().projectId);
  const boundThread = () => {
    const id = entry().threadId;
    return id ? threadOf(id, entry().envId) : undefined;
  };
  const lastThread = () => {
    const id = entry().lastThreadId;
    if (!id || id === entry().threadId) return undefined;
    return threadOf(id, entry().envId);
  };
  const focused = () => automationsSettingsFocus()?.taskId === entry().taskId;
  const focusRef = focusOnRequest(() => entry().taskId, () => automationsSettingsFocus()?.taskId ?? null);
  let rowRef: ViewRef | undefined;

  const toggleEnabled = reactiveTask(async (enabled: boolean) => {
    const result = await setScheduledTaskEnabled(entry(), enabled);
    report(result);
  });

  const runNow = reactiveTask(async () => {
    const result = await runScheduledTaskNow(entry());
    if (!result.ok) {
      showToast(() => runNowErrorText(result), { tone: "error" });
      return;
    }
    const threadId = result.threadId;
    showToast(() => t("automations.runStarted"), {
      tone: "success",
      action: threadId
        ? {
            label: () => t("automations.openThread"),
            onPress: () => {
              openThread(threadId, entry().envId);
              setSettingsOpen(false);
            },
          }
        : undefined,
    });
  });

  const removeTask = reactiveTask(async () => {
    const ok = await askConfirm({
      title: t("automations.deleteTitle"),
      target: { icon: "zap", name: entry().title },
      body: t("automations.deleteBody"),
      action: t("automations.delete"),
      destructive: true,
    });
    if (ok) await reportAsync(deleteScheduledTask(entry()));
  });

  const description = () => {
    const summary = scheduleSummary(entry());
    const workspace = workspaceName(project());
    return workspace ? t("automations.meta", { schedule: summary, workspace }) : summary;
  };

  const detail = () => {
    const last = lastRunSummary(entry());
    const status = entry().lastStatus;
    const bound = boundThread();
    const lastRunThread = lastThread();
    return (
      <View class="items-start gap-1">
        <If when={focused()}>
          <Txt size="small" tone="2" testID={`automation-${entry().taskId}-focused`}>
            {t("automations.focused")}
          </Txt>
        </If>
        <Txt size="small" tone="3" testID={`automation-${entry().taskId}-next`}>
          {t("automations.nextRunLine", { next: nextRunText(entry()) })}
        </Txt>
        <If when={last}>
          {(text) => (
            <Txt size="small" tone={status ? runStatusTone[status] : "3"} testID={`automation-${entry().taskId}-status`}>
              {text()}
            </Txt>
          )}
        </If>
        <If when={bound}>
          {(thread) => (
            <Button
              variant="ghost"
              icon="chat"
              wrap
              label={t("automations.boundThread", { thread: threadTitle(thread()) })}
              testID={`automation-${entry().taskId}-thread`}
              onPress={() => {
                openThread(thread().threadId, entry().envId);
                setSettingsOpen(false);
              }}
            />
          )}
        </If>
        <If when={lastRunThread}>
          {(thread) => (
            <Button
              variant="ghost"
              icon="arrow-right"
              wrap
              label={t("automations.openLastRun", { thread: threadTitle(thread()) })}
              testID={`automation-${entry().taskId}-last-thread`}
              onPress={() => {
                openThread(thread().threadId, entry().envId);
                setSettingsOpen(false);
              }}
            />
          )}
        </If>
      </View>
    );
  };

  return (
    <View testID={`automation-title-${automationSlug(entry().title)}`}>
      <SettingRow
        testID={`automation-${entry().taskId}`}
        title={entry().title}
        description={description()}
        detail={detail()}
        focusable={focused()}
        rowRef={(next) => {
          rowRef = next;
          focusRef(next);
        }}
      >
        <Switch
          testID={`automation-${entry().taskId}-enabled`}
          label={entry().enabled ? t("automations.pause") : t("automations.resume")}
          checked={entry().enabled}
          disabled={!online() || toggleEnabled.busy()}
          onChange={(checked) => {
            rowRef?.focus();
            void toggleEnabled(checked);
          }}
        />
        <Button
          variant="outline"
          testID={`automation-${entry().taskId}-run`}
          label={t("automations.runNow")}
          busy={runNow.busy()}
          disabled={!online() || runNow.busy()}
          onPress={() => void runNow()}
        />
        <IconButton
          icon="trash"
          size={26}
          iconSize={14}
          label={t("automations.delete")}
          tip={{ placement: "top" }}
          testID={`automation-${entry().taskId}-delete`}
          disabled={!online() || removeTask.busy()}
          onPress={() => void removeTask()}
        />
      </SettingRow>
    </View>
  );
}

export function AutomationsPage() {
  const envId = () => settingsTarget();
  const focus = () => automationsSettingsFocus();
  const filterThreadId = () => {
    const current = focus();
    if (!current?.threadId) return null;
    if (current.envId && current.envId !== envId()) return null;
    return current.threadId;
  };
  const filteredThread = () => {
    const id = filterThreadId();
    return id ? threadOf(id, envId()) : undefined;
  };
  const filteredThreadName = () => {
    const thread = filteredThread();
    return thread ? threadTitle(thread) : t("automations.unknownThread");
  };
  const allTasks = () => scheduledTasksIn(envId());
  const visibleTasks = () => {
    const threadId = filterThreadId();
    const list = allTasks();
    return threadId ? list.filter((entry) => entry.threadId === threadId) : list;
  };

  return (
    <View testID="settings-page-automations">
      <SettingsHeader title={t("settings.page.automations")} description={t("automations.hint")} />
      <SettingsScopeSentence onMachineChange={clearAutomationsFocus} />
      <If when={filterThreadId()}>
        <SettingGroup testID="automations-thread-filter">
          <SettingRow
            leading={<Icon name="filter" size={16} tone="3" />}
            title={t("automations.filteredByThread", { thread: filteredThreadName() })}
          >
            <Button
              variant="outline"
              testID="automations-show-all"
              label={t("automations.showAll")}
              onPress={clearAutomationsFocus}
            />
          </SettingRow>
        </SettingGroup>
      </If>
      <SettingGroup>
        <If
          when={visibleTasks().length > 0}
          else={
            <If
              when={allTasks().length > 0}
              else={
                <SettingRow
                  testID="automations-empty"
                  title={t("automations.none")}
                  description={t("automations.noneHint")}
                />
              }
            >
              <SettingRow
                testID="automations-thread-empty"
                title={t("automations.noneForThread")}
                description={t("automations.noneForThreadHint")}
              />
            </If>
          }
        >
          <Each of={visibleTasks()} key={(entry) => entry.taskId}>
            {(entry) => <AutomationRow task={entry()} />}
          </Each>
        </If>
      </SettingGroup>
    </View>
  );
}
