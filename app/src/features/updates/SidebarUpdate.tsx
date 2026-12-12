import { computed, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatDuration, joinParts, tn } from "../../i18n/format";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { dismissToast, showToast } from "../../ui/Toast";
import { appUpgrade, dismissUpdates, laterUpdates, updates } from "../../store/updates";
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
import { openUpdates } from "./dialog";
import { updateNoticeShown, versionMismatch } from "./notice";
import { appUpdateLabel, progressText, updateFailure, updateMachineName } from "./presentation";

const failureToast = "update-failure";

export const visibleUpdateRun = () => {
  const run = updates().run;
  return run && (run.phase !== "finished" || run.failed) ? run : undefined;
};

export function UpdateResults(props: { floating?: boolean }) {
  watch(appUpgrade, (upgrade) => {
    if (!upgrade) return;
    if (!upgrade.verified) {
      showToast(() => t("updates.failure.wrongAppVersion"), { tone: "error" });
      return;
    }
    const installed = () => t("updates.appInstalled", { version: upgrade.version });
    if (upgrade.partial) showToast(() => t("updates.partial"), { tone: "error", detail: installed });
    else showToast(installed, { tone: "success" });
  });
  let notified = 0;
  watch(() => updates().run, (run) => {
    if (!run || run.phase !== "finished" || run.id === notified) return;
    notified = run.id;
    const result = () => {
      if (run.failed) return run.agentsUpdated || run.daemonsUpdated ? t("updates.partial") : t("updates.progress.failed");
      if (run.postponed) return t("updates.postponed");
      if (run.appTarget) return t("updates.appInstalled", { version: run.appTarget });
      if (run.agentsUpdated && run.daemonsUpdated) {
        return t("updates.resultMixed", {
          agents: tn("updates.resultAgents", run.agentsUpdated),
          environments: tn("updates.resultDaemons", run.daemonsUpdated),
        });
      }
      if (run.agentsUpdated) return t("updates.resultUpdated", { targets: tn("updates.resultAgents", run.agentsUpdated) });
      if (run.daemonsUpdated) return t("updates.resultUpdated", { targets: tn("updates.resultDaemons", run.daemonsUpdated) });
      return t("updates.agentUnchanged");
    };
    const detail = () => joinParts(run.machines.flatMap((row) => {
      const machine = updateMachineName(row.envId, row.label);
      return [
        row.daemonError && t("updates.resultDetail", { machine, failure: updateFailure(row.daemonError) }),
        row.agentError && t("updates.resultDetail", { machine, failure: updateFailure(row.agentError) }),
      ].filter((text): text is string => Boolean(text));
    }).concat(run.appError ? [t("updates.resultDetail", { machine: t("settings.about.product"), failure: updateFailure(run.appError) })] : []));
    if (run.failed) showToast(result, { key: failureToast, tone: "error", detail });
    else showToast(result, { tone: run.postponed ? "info" : "success" });
  });
  return (
    <If when={props.floating && visibleUpdateRun()}>
      <Pop testID="updates-floating" class={`absolute bottom-20 right-4 rounded-full p-1 shadow-md ${floating}`}>
        <UpdateControl />
      </Pop>
    </If>
  );
}

function noticeTargets() {
  const view = updates();
  return [
    view.appTarget && (view.appCanInstall || view.appUrl) ? t("updates.noticeVersion", { item: appUpdateLabel(view), version: view.appTarget }) : "",
    view.hasDaemons || versionMismatch() ? t("updates.system") : "",
    view.hasAgents ? t("updates.providers") : "",
  ].filter(Boolean);
}

const checking = () => updates().loadingAgents || updates().loadingApp || updates().loadingRelease;

function noticeLabel() {
  if (checking()) return t("updates.checking");
  const view = updates();
  if (noticeTargets().length === 1) {
    if (view.hasAgents) return t("updates.updateAgents");
    if (view.hasDaemons || versionMismatch()) return t("updates.updateDaemons");
    if (view.appTarget) return t("updates.noticeVersion", { item: appUpdateLabel(view), version: view.appTarget });
  }
  return t("updates.everything");
}

type Machine = UpdateRunView["machines"][number];

function activeMachines(run: UpdateRunView) {
  return run.machines.filter((row) => row.progress !== "done" && row.progress !== "failed");
}

function progressLabel(run: UpdateRunView, now: number, slow?: Machine): string {
  if (run.phase === "countdown" && run.restartAt) {
    return t("updates.restartIn", { seconds: Math.max(0, Math.ceil((run.restartAt - now) / 1_000)) });
  }
  if (run.phase === "installing") return t("updates.progress.restarting");
  if (slow) return updateMachineName(slow.envId, slow.label);
  if (run.phase === "updating") {
    const active = activeMachines(run);
    const [first] = active;
    if (first && active.length === 1 && first.progress !== "waiting") return progressText(first.progress);
    if (!active.length && run.appTarget) return progressText("downloading");
    return t("updates.progressCount", { done: run.done, total: run.machines.length });
  }
  const failed = run.machines.filter((row) => row.progress === "failed");
  const [only] = failed;
  if (only && failed.length === 1) return t("updates.machineFailed", { machine: updateMachineName(only.envId, only.label) });
  if (failed.length > 1) return t("updates.machinesFailed", { count: failed.length });
  return t("updates.progress.failed");
}

function ProgressDetails(props: { run: UpdateRunView; label: string; slow?: Machine; now: number; close: () => void }) {
  const rowProgress = (row: Machine) => {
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
      <If when={props.run.phase === "finished"}>
        <View class="flex-row justify-end gap-1.5">
          <Button testID="updates-dismiss" label={t("updates.dismiss")} onPress={dismissUpdates} />
          <Button testID="updates-retry" variant="outline" icon="refresh" label={t("updates.retry")} onPress={() => {
            props.close();
            openUpdates("failed");
          }} />
        </View>
      </If>
    </View>
  );
}

function UpdateControl(props: { closeDrawer?: () => void }) {
  const now = signal(Date.now());
  const shown = signal(false);
  const clock = pending();
  const phase = computed(() => visibleUpdateRun()?.phase);
  watch(phase, (value) => {
    if (!value) shown.set(false);
    if (!value || value === "finished") return;
    now.set(Date.now());
    clock.every(1_000, () => now.set(Date.now()));
    return clock.cancel;
  });
  const slow = computed(() => visibleUpdateRun()?.machines.find((row) => (
    row.progress === "agents" || row.progress === "downloading" || row.progress === "restarting"
  ) && now() - row.startedAt >= 180_000));
  const label = () => {
    const run = visibleUpdateRun();
    return run ? progressLabel(run, now(), slow()) : noticeLabel();
  };
  const percent = () => {
    const run = visibleUpdateRun();
    if (run?.phase !== "updating") return undefined;
    const active = activeMachines(run);
    if (active.length === 0) return run.appPercent;
    return active.length === 1 && active[0]?.progress === "downloading" ? active[0].percent : undefined;
  };
  const active = () => phase() === "updating" || phase() === "installing" || (!visibleUpdateRun() && checking());
  const icon = (): IconName => {
    const run = visibleUpdateRun();
    if (!run) return checking() ? "refresh" : "arrow-down";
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
    const value = percent();
    return value == null ? label() : `${label()} ${t("list.dot")} ${t("updates.percent", { percent: value })}`;
  };
  const change = (open: boolean) => {
    if (open && phase() === "finished") dismissToast(failureToast);
    if (!open || visibleUpdateRun()) {
      shown.set(open);
      return;
    }
    props.closeDrawer?.();
    openUpdates();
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
            badge={!visibleUpdateRun() && !checking()}
            tip={shown() ? false : { placement: "top", detail: visibleUpdateRun() ? undefined : joinParts(noticeTargets()) }}
          />
        }>
        <If when={visibleUpdateRun()}>{(run) => (
          <ProgressDetails run={run()} now={now()} slow={slow()} label={label()} close={() => {
            shown.set(false);
            props.closeDrawer?.();
          }} />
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
