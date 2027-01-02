import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { joinDots } from "../../i18n/format";
import { reportAsync } from "../../shared/feedback";
import { isOnline } from "../../store/session";
import type { RoutineView, ThreadView, WatchKind, WatchView } from "../../store/types";
import { saveRoutine, switchWatch, workstreamBook } from "../../store/workstreams";
import { ContextMenu } from "../../ui/Menu";
import { AddRow, SettingRow, SettingRows } from "../../ui/Setting";
import { errorStatus } from "../../ui/Status";
import { Switch } from "../../ui/Switch";
import { Txt } from "../../ui/Txt";
import { sidebarNow } from "../sidebar/view";
import { closeWorkstreamDialog } from "./actions";
import { Waiting } from "./parts";
import { nextText, scheduleText } from "./routine";
import { renamingRoutine, RoutineItems, RoutineName } from "./RoutineItems";
import { PageScroll } from "./SettingsPages";
import { startTalk } from "./talk";
import { showProjectPage } from "./viewer";
import { blockedText, watchTitle } from "./watch";

const hints: Partial<Record<WatchKind, () => string>> = {
  findings: () => t("watch.findingsHint"),
  daily: () => t("watch.dailyHint"),
  repository: () => t("watch.repositoryHint"),
};

function OwnRow(props: { project: ThreadView; watch: WatchView }) {
  const blocked = () => (props.watch.enabled ? props.watch.blocked : undefined);
  const status = () => {
    const block = blocked();
    return block ? errorStatus(blockedText(block)) : undefined;
  };
  return (
    <SettingRow testID={`watch-${props.watch.watchId}`} title={watchTitle(props.watch)} description={hints[props.watch.kind]?.()} status={status()}>
      <Switch checked={props.watch.enabled} label={watchTitle(props.watch)} disabled={!isOnline(props.project.envId)} testID={`watch-switch-${props.watch.watchId}`}
        onChange={(enabled) => void reportAsync(switchWatch(props.project, props.watch.watchId, enabled))} />
    </SettingRow>
  );
}

function RoutineRow(props: { project: ThreadView; routine: RoutineView }) {
  const renaming = computed(() => renamingRoutine(props.routine));
  const open = () => {
    closeWorkstreamDialog();
    showProjectPage(props.project, { kind: "routine", routineId: props.routine.routineId });
  };
  const row = () => (
    <SettingRow testID={`routine-${props.routine.routineId}`} title={props.routine.name} editor={renaming() ? <RoutineName project={props.project} routine={props.routine} /> : undefined}
      description={joinDots([scheduleText(props.routine.schedule), nextText(props.routine, sidebarNow())].filter(Boolean))} onPress={renaming() ? undefined : open}>
      <Switch checked={props.routine.enabled} label={props.routine.name} disabled={!isOnline(props.project.envId)} testID={`routine-switch-${props.routine.routineId}`}
        onChange={(enabled) => void reportAsync(saveRoutine(props.project, props.routine.routineId, { enabled }))} />
    </SettingRow>
  );
  return <ContextMenu trigger={row()}><RoutineItems project={props.project} routine={props.routine} /></ContextMenu>;
}

export function RoutinesPage(props: { project: ThreadView }) {
  const book = workstreamBook(() => props.project);
  const own = () => book().watches.filter((watch) => hints[watch.kind] !== undefined);
  const add = () => {
    closeWorkstreamDialog();
    startTalk(props.project, "routine");
  };
  return (
    <Waiting loaded={book().watchesLoaded} error={book().error}>
      <View class="min-h-0 flex-1" testID="project-routines">
        <PageScroll>
          <SettingRows><Each of={own()} key={(watch) => watch.watchId}>{(watch) => <OwnRow project={props.project} watch={watch()} />}</Each></SettingRows>
          <View class="pt-3"><SettingRows>
            <Each of={book().routines} key={(routine) => routine.routineId}>{(routine) => <RoutineRow project={props.project} routine={routine()} />}</Each>
            <AddRow label={t("routine.new")} testID="routines-new" onPress={add} />
          </SettingRows></View>
          <If when={book().routines.length === 0}><View class="px-3 pt-1"><Txt size="small" tone="3" testID="routines-empty">{t("routine.emptyHint")}</Txt></View></If>
        </PageScroll>
      </View>
    </Waiting>
  );
}
