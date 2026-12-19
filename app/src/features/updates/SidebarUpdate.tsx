import { computed, Scroll, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { formatDuration, joinParts } from "../../i18n/format";
import { watch } from "../../lib/reactive";
import { dismissToast } from "../../ui/Toast";
import { detachUpdates, dismissUpdates, updates } from "../../store/updates";
import type { UpdateRunView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Chip } from "../../ui/Chip";
import { InteractiveHoverCard } from "../../ui/InteractiveHoverCard";
import { UpdateMark } from "../../ui/UpdateMark";
import { hoverWidth, isNarrow } from "../../ui/layout";
import { LevelBar } from "../../ui/ContextBar";
import { Pop } from "../../ui/motion";
import { floating } from "../../ui/styles";
import { errorStatus, StatusLine, warningStatus, type Status } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { updateAction } from "./actions";
import { UpdateNotice } from "./UpdateNotice";
import { UpdateHeading, UpdateHighlights } from "./UpdatePreview";
import { updateNoticeShown } from "./notice";
import {
  checkingUpdates, noticeTargets, runClock, runLabel, runText, slowMachine,
  visibleUpdateRun, type RunMachine,
} from "./progress";
import { progressText, updateFailure, updateMachineName } from "./presentation";
import { failureToast, updatedNotice, whatsNew } from "./results";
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

function ProgressDetails(props: { height?: number; run: UpdateRunView; label: string; slow?: RunMachine; now: number; close: () => void; first: (button: ViewRef) => void }) {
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
    return late ? warningStatus(t("updates.slow", { status: progressText(late.progress), time: formatDuration(props.now - late.startedAt) })) : null;
  };
  const downloading = () => props.run.appTarget && props.run.phase === "updating" ? props.run.appTarget : undefined;
  const percent = () => downloading() ? props.run.appPercent ?? undefined : undefined;
  const appLine = () => {
    const version = downloading();
    return version && !runStatus() ? t("updates.appDownloading", { version }) : undefined;
  };
  const ready = () => props.run.phase === "ready";
  const notes = () => ready() ? updates().appNotes?.trim() || undefined : undefined;
  return (
    <View class="gap-3 p-3.5" style={{ width: hoverWidth(320), maxHeight: props.height }} testID="updates-progress-popover">
      <If when={ready()} else={
        <View class="min-w-0 flex-row items-center gap-2">
          <Txt weight="semibold" grow lines={1} testID={appLine() ? "updates-app-progress" : undefined}>{appLine() ?? props.label}</Txt>
          <If when={percent() != null}><Txt size="small" tone="3" tabular>{t("updates.percent", { percent: percent() ?? 0 })}</Txt></If>
        </View>
      }>
        <UpdateHeading />
        <UpdateHighlights />
        <If when={props.run.interrupted > 0}><Txt tone="warning" size="small">{props.label}</Txt></If>
      </If>
      <If when={percent() != null}>
        <LevelBar share={(percent() ?? 0) / 100} testID="updates-download-bar" />
      </If>
      <StatusLine status={runStatus()} testID="updates-run-status" multiline />
      <If when={props.run.machines.length}>
        <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 max-h-[352px] shrink" contentClass="gap-3">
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
      </If>
      <If when={ready()}>
        <View class="flex-row items-center justify-end gap-1.5 border-t border-line-1 pt-3">
          <If when={notes()}>
            {(text) => (
              <View class="grow flex-row">
                <Chip testID="updates-notice-notes" label={t("updates.whatsNew")} accessibilityLabel={t("updates.whatsNew")} onPress={() => {
                  whatsNew.set({ version: props.run.appTarget ?? undefined, notes: text() });
                  props.close();
                }} />
              </View>
            )}
          </If>
          <Button testID="updates-install" buttonRef={props.first} variant="update" round icon="refresh" label={t("updates.restartAndUpdate")} onPress={() => {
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
          <Button testID="updates-retry" buttonRef={props.first} variant="outline" icon="refresh" label={t("updates.retry")} onPress={() => {
            props.close();
            updateAction().press?.();
          }} />
        </View>
      </If>
    </View>
  );
}

export function UpdateDetails(props: { close: () => void; first?: (button: ViewRef) => void; height?: number }) {
  const now = runClock();
  const slow = (run: UpdateRunView) => slowMachine(run, now());
  watch(() => visibleUpdateRun()?.phase === "finished", (failed) => {
    if (failed) dismissToast(failureToast);
  });
  const first = (button: ViewRef) => props.first?.(button);
  return (
    <If when={visibleUpdateRun()} else={<UpdateNotice close={props.close} first={first} height={props.height} />}>
      {(run) => <ProgressDetails height={props.height} run={run()} now={now()} slow={slow(run())} label={runLabel(run(), now(), slow(run()))} close={props.close} first={first} />}
    </If>
  );
}

function UpdateControl() {
  const now = runClock();
  const action = computed(updateAction);
  const phase = () => visibleUpdateRun()?.phase;
  const active = () => phase() === "updating" || phase() === "installing" || checkingUpdates();
  const detail = () => {
    const run = visibleUpdateRun();
    if (run) return runText(run, now(), slowMachine(run, now()));
    return joinParts(noticeTargets()) || action().label;
  };
  return (
    <View class="relative shrink-0 self-center" testID={visibleUpdateRun() ? "updates-capsule" : undefined}>
      <View testID={phase() === "ready" ? "updates-ready" : undefined}>
        <InteractiveHoverCard
          label={active() ? detail() : action().label}
          testID="sidebar-updates"
          cardID="updates-card"
          placement="top"
          offset={8}
          delay={250}
          hoverCorridor
          triggerClass="size-7 items-center justify-center rounded-full hover:opacity-85 active:opacity-70"
          onPointerPress={isNarrow() ? undefined : action().press}
          trigger={<UpdateMark icon={action().icon} active={active()} failed={phase() === "finished"} />}
        >
          {(close, first) => <UpdateDetails close={close} first={first} />}
        </InteractiveHoverCard>
      </View>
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
