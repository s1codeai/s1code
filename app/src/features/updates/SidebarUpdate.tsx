import { computed, Scroll, signal, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { formatDuration, joinParts } from "../../i18n/format";
import { dismissToast } from "../../ui/Toast";
import { detachUpdates, dismissUpdates, updates } from "../../store/updates";
import type { UpdateRunView } from "../../store/types";
import { Button } from "../../ui/Button";
import { ContextMenu, MenuItem } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { UpdateButton } from "../../ui/UpdateButton";
import { hoverMargin, hoverWidth } from "../../ui/layout";
import { LevelBar } from "../../ui/ContextBar";
import { Pop } from "../../ui/motion";
import { floating } from "../../ui/styles";
import { Popover, popoverRoom } from "../../ui/Popover";
import { errorStatus, StatusLine, warningStatus, type Status } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { updateAction } from "./actions";
import { ReleaseNotes } from "./dialog";
import { UpdateNotice } from "./UpdateNotice";
import { canPreviewUpdates, UpdateHeading, UpdatePreview } from "./UpdatePreview";
import { dismissUpdateNotice, updateNoticeShown } from "./notice";
import {
  checkingUpdates, noticeTargets, runClock, runLabel, runText, slowMachine,
  visibleUpdateRun, type RunMachine,
} from "./progress";
import { progressText, updateFailure, updateMachineName } from "./presentation";
import { failureToast, updatedNotice } from "./results";
import { UpdatedStrip } from "./Updated";
import { scrollbarTheme } from "../../ui/scrollbar";

export { visibleUpdateRun } from "./progress";

export function FloatingUpdate(props: { shown: boolean; sidebarHidden: boolean }) {
  const button = () => props.shown && visibleUpdateRun() !== undefined;
  const strip = () => props.sidebarHidden && updatedNotice() !== null;
  return (
    <If when={button() || strip()}>
      <View class="@container absolute inset-x-4 bottom-20 flex-row items-center justify-end gap-2" style={{ pointerEvents: "box-none" }}>
        <If when={strip()}><UpdatedStrip raised /></If>
        <If when={button()}>
          <Pop testID="updates-floating" class={`rounded-full p-0.5 shadow-md ${floating}`}>
            <UpdateControl />
          </Pop>
        </If>
      </View>
    </If>
  );
}

function ProgressDetails(props: { height?: number; run: UpdateRunView; label: string; slow?: RunMachine; now: number; close: () => void }) {
  const rowProgress = (row: RunMachine) => {
    const text = progressText(row.progress);
    if (row.progress === "done" || row.progress === "failed" || row.progress === "waiting" || row.progress === "ready") return text;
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
    <View class="gap-3 p-4" style={{ width: hoverWidth(376), maxHeight: props.height }} testID="updates-progress-popover">
      <If when={props.run.phase === "ready"} else={<Txt weight="semibold">{props.label}</Txt>}>
        <UpdateHeading />
        <If when={props.run.interrupted > 0}><Txt tone="warning" size="small">{props.label}</Txt></If>
      </If>
      <StatusLine status={runStatus()} testID="updates-run-status" multiline />
      <If when={props.run.appTarget && props.run.appPercent != null && props.run.phase === "updating"}>
        <LevelBar share={(props.run.appPercent ?? 0) / 100} testID="updates-download-bar" />
      </If>
      <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 max-h-[352px] shrink" contentClass="gap-3">
        <If when={props.run.phase === "ready" ? updates().appNotes?.trim() : undefined}>
          {(notes) => <ReleaseNotes notes={notes()} />}
        </If>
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
      <If when={props.run.phase === "ready"}>
        <View class="flex-row justify-end border-t border-line-1 pt-3">
          <Button testID="updates-install" variant="update" round icon="refresh" label={t("updates.restartAndUpdate")} onPress={() => {
            props.close();
            updateAction().press?.();
          }} />
        </View>
      </If>
      <If when={props.run.canDetach && props.slow?.progress === "agents" && !props.run.detached}>
        <View class="flex-row justify-end">
          <Button testID="updates-detach" variant="outline" label={t("updates.detach")} onPress={detachUpdates} />
        </View>
      </If>
      <If when={props.run.phase === "finished"}>
        <View class="flex-row justify-end gap-1.5">
          <Button testID="updates-dismiss" label={t("updates.dismiss")} onPress={() => {
            props.close();
            dismissUpdates();
          }} />
          <Button testID="updates-retry" variant="outline" icon="refresh" label={t("updates.retry")} onPress={() => {
            props.close();
            updateAction().press?.();
          }} />
        </View>
      </If>
    </View>
  );
}

export function UpdateDetails(props: { close: () => void; height?: number }) {
  const now = runClock();
  const slow = (run: UpdateRunView) => slowMachine(run, now());
  return (
    <If when={visibleUpdateRun()} else={<UpdateNotice close={props.close} height={props.height} />}>
      {(run) => <ProgressDetails height={props.height} run={run()} now={now()} slow={slow(run())} label={runLabel(run(), now(), slow(run()))} close={props.close} />}
    </If>
  );
}

function UpdateControl() {
  const now = runClock();
  const shown = signal(false);
  const menu = signal(false);
  const anchor = signal<ViewRef | null>(null);
  const room = popoverRoom(shown);
  const fit = () => room.fit("top");
  const action = computed(updateAction);
  const phase = () => visibleUpdateRun()?.phase;
  const active = () => phase() === "updating" || phase() === "installing" || checkingUpdates();
  const detail = () => {
    const run = visibleUpdateRun();
    if (run) return runText(run, now(), slowMachine(run, now()));
    return joinParts(noticeTargets()) || action().label;
  };
  const tooltip = () => {
    if (shown() || menu()) return undefined;
    if (canPreviewUpdates()) return <UpdatePreview action={action().label} />;
    return active() ? <Tip placement="top" label={detail()} /> : <Tip placement="top" label={action().label} detail={detail()} />;
  };
  const change = (open: boolean) => {
    if (open && phase() === "finished") dismissToast(failureToast);
    shown.set(open);
  };
  const close = () => change(false);
  const press = () => {
    const run = action().press;
    if (run) {
      close();
      run();
    } else change(!shown());
  };
  return (
    <View class="relative shrink-0 self-center" testID={visibleUpdateRun() ? "updates-capsule" : undefined}>
      <ContextMenu onOpenChange={menu.set} trigger={
        <View testID={phase() === "ready" ? "updates-ready" : undefined}>
          <UpdateButton label={action().label} detail={detail()} tooltip={tooltip()} icon={action().icon}
            active={active()} failed={phase() === "finished"}
            buttonRef={(view) => { room.ref(view); anchor.set(view); }} onPress={press} />
        </View>
      }>
        <MenuItem icon="info" label={t("updates.details")} onSelect={() => change(true)} testID="updates-show-details" />
        <If when={!visibleUpdateRun() && updateNoticeShown()}>
          <MenuItem label={t("updates.dismissNotice")} onSelect={dismissUpdateNotice} />
        </If>
        <If when={phase() === "finished"}>
          <MenuItem label={t("updates.dismiss")} onSelect={dismissUpdates} />
        </If>
      </ContextMenu>
      <Popover open={shown()} onOpenChange={change} placement={fit().placement} align="end" margin={hoverMargin()} anchor={anchor()}>
        <UpdateDetails close={close} height={fit().height} />
      </Popover>
    </View>
  );
}

export function SidebarUpdate() {
  return (
    <If when={visibleUpdateRun() || (updateNoticeShown() && !updatedNotice())}>
      <UpdateControl />
    </If>
  );
}
