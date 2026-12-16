import { computed, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatDuration, joinParts } from "../../i18n/format";
import { dismissToast } from "../../ui/Toast";
import { detachUpdates, dismissUpdates, laterUpdates } from "../../store/updates";
import type { UpdateRunView } from "../../store/types";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import type { IconName } from "../../ui/icons";
import { LevelBar } from "../../ui/ContextBar";
import { Pop, ProgressRing } from "../../ui/motion";
import { floating, type Tone } from "../../ui/styles";
import { Popover, popoverRoom } from "../../ui/Popover";
import { errorStatus, StatusLine, warningStatus, type Status } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { requestUpdates } from "./dialog";
import { noticeLabel, UpdateNotice } from "./UpdateNotice";
import { updateNoticeShown } from "./notice";
import {
  activeMachines, checkingUpdates, noticeTargets, runClock, runLabel, runPercent, runText, slowMachine,
  visibleUpdateRun, type RunMachine,
} from "./progress";
import { progressText, updateFailure, updateMachineName } from "./presentation";
import { failureToast } from "./results";

export { visibleUpdateRun } from "./progress";

export function FloatingUpdate(props: { shown: boolean }) {
  return (
    <If when={props.shown && visibleUpdateRun()}>
      <Pop testID="updates-floating" class={`absolute bottom-20 right-4 rounded-full p-1 shadow-md ${floating}`}>
        <UpdateControl />
      </Pop>
    </If>
  );
}

function ProgressDetails(props: { run: UpdateRunView; label: string; slow?: RunMachine; now: number; close: () => void }) {
  const rowProgress = (row: RunMachine) => {
    const text = progressText(row.progress);
    if (row.progress === "done" || row.progress === "failed" || row.progress === "waiting") return text;
    const detail = row.percent != null && row.progress === "downloading"
      ? t("updates.percent", { percent: row.percent })
      : formatDuration(Math.max(0, props.now - row.startedAt));
    return `${text} ${t("list.dot")} ${detail}`;
  };
  const runStatus = (): Status | null => {
    const failure = props.run.appError;
    if (failure) return errorStatus(updateFailure(failure));
    const late = props.slow;
    if (late) return warningStatus(t("updates.slow", { status: progressText(late.progress), time: formatDuration(props.now - late.startedAt) }));
    const version = props.run.appTarget && props.run.phase === "updating" ? props.run.appTarget : undefined;
    if (!version) return null;
    return {
      tone: "neutral",
      text: props.run.appPercent != null
        ? t("updates.appDownloadingPercent", { version, percent: props.run.appPercent })
        : t("updates.appDownloading", { version }),
      testID: "updates-app-progress",
    };
  };
  return (
    <View class="w-[290px] gap-2 p-3" testID="updates-progress-popover">
      <Txt weight="semibold">{props.label}</Txt>
      <StatusLine status={runStatus()} testID="updates-run-status" multiline />
      <If when={props.run.appTarget && props.run.appPercent != null && props.run.phase === "updating"}>
        <LevelBar share={(props.run.appPercent ?? 0) / 100} testID="updates-download-bar" />
      </If>
      <Scroll smoothWheel class="max-h-[240px]" contentClass="gap-2">
        <Each of={props.run.machines} key={(row) => row.envId}>{(row) => (
          <View class="gap-0.5" testID={`update-progress-${row().envId}`}>
            <View class="min-w-0 flex-row justify-between gap-2">
              <Txt size="small" weight="medium" lines={1} shrink>{updateMachineName(row().envId, row().label)}</Txt>
              <Txt size="small" tone={row().progress === "failed" ? "destructive" : "3"} tabular>{rowProgress(row())}</Txt>
            </View>
            <If when={row().progress === "downloading" && row().percent != null}>
              <LevelBar share={(row().percent ?? 0) / 100} />
            </If>
            <StatusLine multiline status={errorStatus([row().daemonError, row().agentError]
              .flatMap((failure) => failure ? [updateFailure(failure)] : []).join(" "))} />
          </View>
        )}</Each>
      </Scroll>
      <If when={props.run.phase === "countdown"}>
        <View class="flex-row justify-end">
          <Button testID="updates-later" variant="outline" label={t("updates.later")} onPress={laterUpdates} />
        </View>
      </If>
      <If when={props.run.canDetach && props.slow?.progress === "agents" && !props.run.detached}>
        <View class="flex-row justify-end">
          <Button testID="updates-detach" variant="outline" label={t("updates.detach")} onPress={detachUpdates} />
        </View>
      </If>
      <If when={props.run.phase === "finished"}>
        <View class="flex-row justify-end gap-1.5">
          <Button testID="updates-dismiss" label={t("updates.dismiss")} onPress={dismissUpdates} />
          <Button testID="updates-retry" variant="outline" icon="refresh" label={t("updates.retry")} onPress={() => {
            props.close();
            requestUpdates("failed");
          }} />
        </View>
      </If>
    </View>
  );
}

function UpdateControl(props: { closeDrawer?: () => void }) {
  const now = runClock();
  const shown = signal(false);
  const room = popoverRoom(shown);
  const fit = () => room.fit("top");
  const phase = computed(() => visibleUpdateRun()?.phase);
  const slow = computed(() => {
    const run = visibleUpdateRun();
    return run ? slowMachine(run, now()) : undefined;
  });
  const label = () => {
    const run = visibleUpdateRun();
    return run ? runLabel(run, now(), slow()) : noticeLabel();
  };
  const percent = () => {
    const run = visibleUpdateRun();
    return run ? runPercent(run) : undefined;
  };
  const active = () => phase() === "updating" || phase() === "installing" || (!visibleUpdateRun() && checkingUpdates());
  const icon = (): IconName => {
    const run = visibleUpdateRun();
    if (!run) return checkingUpdates() ? "refresh" : "arrow-down";
    if (run.phase === "finished") return "alert-circle";
    if (run.phase === "countdown" || run.phase === "installing") return "refresh";
    const machines = activeMachines(run);
    return machines.length > 0 && machines.every((row) => row.progress === "restarting") ? "refresh" : "arrow-down";
  };
  const tone = (): Tone | undefined => {
    if (phase() === "finished") return "destructive";
    if (phase() === "countdown" || slow()) return "warning";
    return undefined;
  };
  const buttonLabel = () => {
    const run = visibleUpdateRun();
    return run ? runText(run, now(), slow()) : label();
  };
  const close = () => {
    shown.set(false);
    props.closeDrawer?.();
  };
  const change = (open: boolean) => {
    if (open && phase() === "finished") dismissToast(failureToast);
    shown.set(open);
  };
  return (
    <View class="relative shrink-0 self-center" testID={visibleUpdateRun() ? "updates-capsule" : undefined}>
      <Popover open={shown()} onOpenChange={change} placement={fit().placement} align="end"
        trigger={
          <IconButton
            buttonRef={room.ref}
            testID="sidebar-updates"
            icon={icon()}
            tone={tone()}
            label={buttonLabel()}
            selected={shown()}
            badge={!visibleUpdateRun() && !checkingUpdates()}
            tip={shown() ? false : { placement: "top", detail: visibleUpdateRun() ? undefined : joinParts(noticeTargets()) }}
          />
        }>
        <If when={visibleUpdateRun()} else={<UpdateNotice close={close} height={fit().height} />}>{(run) => (
          <ProgressDetails run={run()} now={now()} slow={slow()} label={label()} close={close} />
        )}</If>
      </Popover>
      <If when={active()}><ProgressRing testID="updates-button-progress" percent={percent()} /></If>
    </View>
  );
}

export function SidebarUpdate(props: { closeDrawer: () => void }) {
  return (
    <If when={visibleUpdateRun() || updateNoticeShown()}>
      <UpdateControl closeDrawer={props.closeDrawer} />
    </If>
  );
}
