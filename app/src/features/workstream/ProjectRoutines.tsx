import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { formatStamp } from "../../i18n/format";
import { watch } from "../../lib/reactive";
import { reportAsync } from "../../shared/feedback";
import { startRename, endRename, isRenaming } from "../../shared/rename";
import { showProjectChat } from "../../shared/projectPanel";
import { isOnline, threadOf } from "../../store/session";
import type { RoutineChange, RoutineRunStatus, RoutineRunView, RoutineScheduleView, RoutineView, ThreadView } from "../../store/types";
import { removeRoutine, runRoutine, saveRoutine, workstreamBook } from "../../store/workstreams";
import { Button } from "../../ui/Button";
import { InlineInput } from "../../ui/InlineInput";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { Select } from "../../ui/Select";
import { SettingRow, SettingRows } from "../../ui/Setting";
import { Switch } from "../../ui/Switch";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { prefs } from "../settings/prefs";
import { sidebarNow } from "../sidebar/view";
import type { Tone } from "../../ui/styles";
import { routineItem } from "./items";
import { PageBar, PaneScroll, Waiting } from "./parts";
import { readTime, repeatOf, repeatOptions, scheduleFor, MORNING, type Repeat } from "./routine";
import { talkAbout } from "./talk";

const runLabels: Record<RoutineRunStatus, { tone: Tone; text: () => string }> = {
  running: { tone: "focus", text: () => t("routine.run.running") },
  done: { tone: "2", text: () => t("routine.run.done") },
  failed: { tone: "destructive", text: () => t("routine.run.failed") },
  skipped: { tone: "3", text: () => t("routine.run.skipped") },
};

function ScheduleFields(props: { schedule: RoutineScheduleView; disabled?: boolean; testID: string; onChange: (schedule: RoutineScheduleView) => void }) {
  const change = (repeat: Repeat) => { if (repeat !== "custom") props.onChange(scheduleFor(repeat, props.schedule.time)); };
  return (
    <>
      <Select value={repeatOf(props.schedule)} label={t("routine.when")} options={repeatOptions(props.schedule)} disabled={props.disabled} testID={`${props.testID}-repeat`} onChange={change} />
      <If when={props.schedule.time}>
        {(time) => <TextField value={time()} label={t("routine.time")} placeholder={MORNING} width="tiny" disabled={props.disabled} testID={`${props.testID}-time`} onCommit={(text) => {
          const next = readTime(text);
          if (next && next !== time()) props.onChange({ ...props.schedule, time: next });
        }} />}
      </If>
    </>
  );
}

function Runs(props: { runs: RoutineRunView[] }) {
  return (
    <View class="pt-5" testID="routine-runs">
      <Txt size="small" tone="3">{t("routine.runs")}</Txt>
      <Each of={props.runs} key={(run) => String(run.at)}>
        {(run) => (
          <View class="min-h-9 flex-row items-center gap-3 border-b border-line-1 py-1.5">
            <Txt grow lines={2} tone={runLabels[run().status].tone}>{run().summary || runLabels[run().status].text()}</Txt>
            <Txt size="small" tone="4" tabular lines={1}>{formatStamp(run().at, prefs().timeFormat, sidebarNow())}</Txt>
          </View>
        )}
      </Each>
    </View>
  );
}

function RoutineDetail(props: { project: ThreadView; routine: RoutineView; onBack: () => void }) {
  const online = () => isOnline(props.project.envId);
  const save = (change: RoutineChange) => reportAsync(saveRoutine(props.project, props.routine.routineId, change));
  const key = () => `routine:${props.routine.routineId}`;
  const renaming = computed(() => isRenaming(key(), "panel"));
  const chat = () => props.routine.threadId ? threadOf(props.routine.threadId, props.project.envId) : undefined;
  return (
    <PaneScroll project={props.project} testID="routine-detail" class="px-4 pb-8 pt-4" head={
      <PageBar project={props.project} title={props.routine.name} editor={renaming() ? (
        <InlineInput testID="routine-name-input" value={props.routine.name} label={t("more.rename")} onDone={(value) => {
          endRename();
          const name = value?.trim();
          if (name && name !== props.routine.name) void save({ name });
        }} />
      ) : undefined} actions={<>
        <Button variant="outline" icon="play" label={t("routine.runNow")} disabled={!online()} testID="routine-run" onPress={() => void reportAsync(runRoutine(props.project, props.routine.routineId))} />
        <Menu label={t("routine.more")} align="end" trigger={<MenuIconTrigger icon="more" label={t("routine.more")} testID="routine-more" />}>
          <If when={chat()}>{(thread) => <MenuItem icon="chat" label={t("feed.openChat")} testID="routine-chat" onSelect={() => showProjectChat(props.project, thread())} />}</If>
          <MenuItem icon="rename" label={t("more.rename")} disabled={!online()} testID="routine-rename" onSelect={() => startRename(key(), "panel")} />
          <MenuSeparator />
          <MenuItem icon="trash" destructive label={t("routine.remove")} disabled={!online()} testID="routine-remove" onSelect={() => {
            props.onBack();
            void reportAsync(removeRoutine(props.project, props.routine.routineId));
          }} />
        </Menu>
      </>} />
    }>
      <View class="gap-1 pb-3">
        <Txt size="small" tone="3">{t("routine.what")}</Txt>
        <View selectable><Txt size="step" testID="routine-prompt">{props.routine.prompt}</Txt></View>
        <View class="flex-row pt-1.5"><Button variant="outline" label={t("talk.change")} testID="routine-talk" onPress={() => talkAbout(props.project, routineItem(props.routine))} /></View>
      </View>
      <View class="-mx-3">
        <SettingRows>
          <SettingRow title={t("routine.when")}><ScheduleFields schedule={props.routine.schedule} disabled={!online()} testID="routine" onChange={(schedule) => void save({ schedule })} /></SettingRow>
          <SettingRow title={t("routine.quiet")}><Switch checked={props.routine.quiet} label={t("routine.quiet")} disabled={!online()} testID="routine-quiet" onChange={(quiet) => void save({ quiet })} /></SettingRow>
          <SettingRow title={t("routine.enabled")}><Switch checked={props.routine.enabled} label={t("routine.enabled")} disabled={!online()} testID="routine-enabled" onChange={(enabled) => void save({ enabled })} /></SettingRow>
        </SettingRows>
      </View>
      <If when={props.routine.runs.length > 0}><Runs runs={props.routine.runs} /></If>
    </PaneScroll>
  );
}

export function RoutinePage(props: { project: ThreadView; routineId: string; onBack: () => void }) {
  const book = workstreamBook(() => props.project);
  const routine = () => book().routines.find((entry) => entry.routineId === props.routineId);
  watch(() => book().routinesLoaded && !routine(), (gone) => { if (gone) props.onBack(); });
  return (
    <Waiting loaded={book().routinesLoaded} error={book().error}>
      <If when={routine()}>{(entry) => <RoutineDetail project={props.project} routine={entry()} onBack={props.onBack} />}</If>
    </Waiting>
  );
}
