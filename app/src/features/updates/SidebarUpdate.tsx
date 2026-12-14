import { computed, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatDuration, joinParts } from "../../i18n/format";
import { dismissToast } from "../../ui/Toast";
import { detachUpdates, dismissUpdates, laterUpdates, updates } from "../../store/updates";
import type { UpdateRunView } from "../../store/types";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import type { IconName } from "../../ui/icons";
import { LevelBar } from "../../ui/ContextBar";
import { Pop, ProgressRing } from "../../ui/motion";
import { floating, type Tone } from "../../ui/styles";
import { Popover } from "../../ui/Popover";
import { errorStatus, StatusLine, warningStatus, type Status } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { ReleaseNotes, requestUpdates } from "./dialog";
import { dismissUpdateNotice, updateNoticeShown, versionMismatch } from "./notice";
import {
  activeMachines, checkingUpdates, noticeTargets, runClock, runLabel, runPercent, runText, slowMachine,
  visibleUpdateRun, type RunMachine,
} from "./progress";
import { appUpdateLabel, appVersions, progressText, updateFailure, updateMachineName } from "./presentation";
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

function noticeLabel() {
  if (checkingUpdates()) return t("updates.checking");
  const view = updates();
  if (noticeTargets().length === 1) {
    if (view.hasAgents) return t("updates.updateAgents");
    if (view.hasDaemons || versionMismatch()) return t("updates.updateDaemons");
    if (view.appTarget) return t("updates.noticeVersion", { item: appUpdateLabel(view), version: view.appTarget });
  }
  return t("updates.everything");
}

function NoticeDetails(props: { close: () => void }) {
  const view = () => updates();
  const lines = computed(() => {
    const current = view();
    const app = current.appTarget ? [{ key: "app", name: t("settings.about.product"), versions: appVersions(current) }] : [];
    const machines = current.machines.flatMap((machine) => {
      const name = updateMachineName(machine.envId, machine.label);
      const daemon = machine.action
        ? [{ key: `daemon:${machine.envId}`, name, versions: t("updates.versions", { current: machine.current ?? "—", target: machine.target ?? "—" }) }]
        : [];
      const agents = machine.agents.filter((agent) => agent.oneClick).map((agent) => ({
        key: `agent:${machine.envId}:${agent.agentId}`,
        name: agent.name,
        versions: t("updates.versions", { current: agent.current ?? "—", target: agent.latest ?? "—" }),
      }));
      return [...daemon, ...agents];
    });
    return [...app, ...machines];
  });
  return (
    <View class="w-[290px] gap-2 p-3" testID="updates-notice-popover">
      <Txt weight="semibold">{noticeLabel()}</Txt>
      <View class="gap-1">
        <Each of={lines()} key={(line) => line.key}>{(line) => (
          <View class="min-w-0 flex-row justify-between gap-2">
            <Txt size="small" weight="medium" lines={1} shrink>{line().name}</Txt>
            <Txt size="small" tone="3" tabular lines={1} shrink>{line().versions}</Txt>
          </View>
        )}</Each>
      </View>
      <If when={view().appNotes}>{(notes) => <ReleaseNotes notes={notes()} />}</If>
      <View class="flex-row justify-end gap-1.5">
        <If when={updateNoticeShown()}>
          <Button testID="updates-dismiss-notice" label={t("updates.dismissNotice")} onPress={() => {
            dismissUpdateNotice();
            props.close();
          }} />
        </If>
        <Button testID="updates-notice-start" variant="outline" icon="arrow-down" label={t("updates.updateAll")}
          disabled={checkingUpdates()} onPress={() => {
            props.close();
            requestUpdates();
          }} />
      </View>
    </View>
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
      <Scroll class="max-h-[240px]" contentClass="gap-2">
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
      <If when={props.run.phase === "updating" && props.slow?.progress === "agents" && !props.run.detached}>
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
    if (open && !visibleUpdateRun() && checkingUpdates()) return;
    shown.set(open);
  };
  return (
    <View class="relative shrink-0 self-center" testID={visibleUpdateRun() ? "updates-capsule" : undefined}>
      <Popover open={shown()} onOpenChange={change} placement="top" align="end"
        trigger={
          <IconButton
            testID="sidebar-updates"
            icon={icon()}
            tone={tone()}
            label={buttonLabel()}
            selected={shown()}
            badge={!visibleUpdateRun() && !checkingUpdates()}
            tip={shown() ? false : { placement: "top", detail: visibleUpdateRun() ? undefined : joinParts(noticeTargets()) }}
          />
        }>
        <If when={visibleUpdateRun()} else={<NoticeDetails close={close} />}>{(run) => (
          <ProgressDetails run={run()} now={now()} slow={slow()} label={label()} close={close} />
        )}</If>
      </Popover>
      <If when={active()}><ProgressRing testID="updates-button-progress" percent={percent()} /></If>
    </View>
  );
}

export function SidebarUpdate(props: { closeDrawer: () => void }) {
  return (
    <If when={visibleUpdateRun() || updates().loadingAgents || updateNoticeShown()}>
      <UpdateControl closeDrawer={props.closeDrawer} />
    </If>
  );
}
