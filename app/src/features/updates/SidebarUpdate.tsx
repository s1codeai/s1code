import { computed, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatDuration, joinParts, tn } from "../../i18n/format";
import { persisted, strings } from "../../lib/persisted";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { reportAsync } from "../../shared/feedback";
import { showToast } from "../../ui/Toast";
import { dismissUpdates, laterUpdates, retryUpdates, updates } from "../../store/updates";
import type { UpdateMachineView, UpdateRunView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Glyph, type GlyphKind } from "../../ui/Glyph";
import { IconButton } from "../../ui/IconButton";
import { ListItem } from "../../ui/ListItem";
import { Popover } from "../../ui/Popover";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { openUpdates } from "./dialog";
import { updateNoticeShown } from "./notice";
import { progressText, updateFailure, updateMachineName } from "./presentation";

const visibleRun = () => {
  const run = updates().run;
  return run && (run.phase !== "finished" || run.failed) ? run : undefined;
};

export function UpdateResults() {
  let notified = 0;
  watch(() => updates().run, (run) => {
    if (!run || run.phase !== "finished" || run.id === notified) return;
    notified = run.id;
    const result = () => {
      if (run.agentsUpdated && run.daemonsUpdated) {
        return t("updates.resultMixed", {
          agents: tn("updates.resultAgents", run.agentsUpdated),
          environments: tn("updates.resultDaemons", run.daemonsUpdated),
        });
      }
      if (run.agentsUpdated) return t("updates.resultUpdated", { targets: tn("updates.resultAgents", run.agentsUpdated) });
      if (run.daemonsUpdated) return t("updates.resultUpdated", { targets: tn("updates.resultDaemons", run.daemonsUpdated) });
      return t("updates.progress.failed");
    };
    const detail = () => joinParts(run.machines.flatMap((row) => {
      const failed = row.daemonError ?? row.agentError;
      return failed ? [t("updates.resultDetail", {
        machine: updateMachineName(row.envId, row.label), failure: updateFailure(failed),
      })] : [];
    }).concat(run.appError ? [updateFailure(run.appError)] : []));
    if (run.failed || run.agentsUpdated || run.daemonsUpdated) showToast(result, run.failed ? { tone: "error", detail } : { tone: "success" });
  });
  return null;
}

type CapsuleAction = "later" | "retry" | "dismiss";

const capsuleActions: Record<CapsuleAction, { label: () => string; run: () => void }> = {
  later: { label: () => t("updates.later"), run: laterUpdates },
  retry: { label: () => t("updates.retry"), run: () => { void reportAsync(retryUpdates()); } },
  dismiss: { label: () => t("updates.dismiss"), run: dismissUpdates },
};

function CapsuleButton(props: { action: CapsuleAction; inline?: boolean }) {
  const selected = () => capsuleActions[props.action];
  return <Button
    testID={`updates-${props.inline ? "inline-" : ""}${props.action}`}
    label={selected().label()}
    variant={props.action === "retry" ? "outline" : "ghost"}
    onPress={() => selected().run()}
  />;
}

function ProgressCapsule(props: { run: UpdateRunView }) {
  const now = signal(Date.now());
  const shown = signal(false);
  const clock = pending();
  watch(() => props.run.phase, (phase) => {
    now.set(Date.now());
    if (phase === "finished") return;
    clock.every(1_000, () => now.set(Date.now()));
    return clock.cancel;
  });
  const slow = computed(() => props.run.machines.find((row) => (
    row.progress === "agents" || row.progress === "downloading" || row.progress === "restarting"
  ) && now() - row.startedAt >= 180_000));
  const label = () => {
    if (props.run.phase === "countdown" && props.run.restartAt) {
      return t("updates.restartIn", { seconds: Math.max(0, Math.ceil((props.run.restartAt - now()) / 1_000)) });
    }
    if (props.run.phase === "installing") return t("updates.progress.restarting");
    const waiting = slow();
    if (waiting) return updateMachineName(waiting.envId, waiting.label);
    if (props.run.phase !== "finished") {
      if (props.run.machines.length === 0 && props.run.appTarget) {
        const percent = props.run.appPercent;
        return percent != null
          ? t("updates.appDownloadingPercent", { version: props.run.appTarget, percent })
          : t("updates.appDownloading", { version: props.run.appTarget });
      }
      return t("updates.progressCount", { done: props.run.done, total: props.run.machines.length });
    }
    const failed = props.run.machines.filter((row) => row.progress === "failed");
    const [only] = failed;
    if (only && failed.length === 1) return t("updates.machineFailed", { machine: updateMachineName(only.envId, only.label) });
    if (failed.length > 1) return t("updates.machinesFailed", { count: failed.length });
    return props.run.failed ? t("updates.progress.failed") : t("updates.progress.done");
  };
  const action = (): CapsuleAction | undefined => {
    if (props.run.phase === "countdown") return "later";
    if (props.run.phase === "finished") return props.run.retry ? "retry" : "dismiss";
    return undefined;
  };
  const glyph = (): GlyphKind => {
    if (props.run.phase === "finished") return props.run.failed ? "destructive" : "success";
    if (slow()) return "warning";
    return "spin";
  };
  const popup = () => (
    <Popover
      open={shown()}
      onOpenChange={shown.set}
      placement="top"
      trigger={<ListItem testID="updates-capsule" label={label()} leading={<Glyph kind={glyph()} />} selected={shown()} />}
    >
      <View class="w-[290px] gap-2 p-3" testID="updates-progress-popover">
        <Txt weight="semibold">{label()}</Txt>
        <If when={slow()}>{(row) => (
          <Txt size="small" tone="warning">{t("updates.slow", {
            status: progressText(row().progress), time: formatDuration(now() - row().startedAt),
          })}</Txt>
        )}</If>
        <If when={props.run.appTarget && props.run.phase === "updating" ? props.run.appTarget : undefined}>
          {(version) => (
            <Txt size="small" tone="3" testID="updates-app-progress">
              {props.run.appPercent != null
                ? t("updates.appDownloadingPercent", { version: version(), percent: props.run.appPercent })
                : t("updates.appDownloading", { version: version() })}
            </Txt>
          )}
        </If>
        <If when={props.run.appError}>{(failure) => <Txt size="small" tone="destructive">{updateFailure(failure())}</Txt>}</If>
        <Scroll class="max-h-[240px]" contentClass="gap-2">
          <Each of={props.run.machines} key={(row) => row.envId}>{(row) => (
            <View class="gap-1" testID={`update-progress-${row().envId}`}>
              <View class="min-w-0 flex-row justify-between gap-2">
                <Txt size="small" weight="medium" shrink>{updateMachineName(row().envId, row().label)}</Txt>
                <Txt size="small" tone={row().progress === "failed" ? "destructive" : "3"}>{progressText(row().progress)}</Txt>
              </View>
              <If when={row().progress !== "done" && row().progress !== "failed" && row().progress !== "waiting"}>
                <Txt size="small" tone="4" tabular>{(() => {
                  const percent = row().percent;
                  return percent != null && row().progress === "downloading"
                    ? t("updates.percent", { percent })
                    : formatDuration(Math.max(0, now() - row().startedAt));
                })()}</Txt>
              </If>
              <If when={row().daemonError}>{(failure) => <Txt size="small" tone="destructive">{updateFailure(failure())}</Txt>}</If>
              <If when={row().agentError}>{(failure) => <Txt size="small" tone="destructive">{updateFailure(failure())}</Txt>}</If>
            </View>
          )}</Each>
        </Scroll>
        <View class="flex-row justify-end gap-1.5">
          <If when={action() === "retry"}><CapsuleButton action="dismiss" /></If>
          <If when={action()}>{(value) => <CapsuleButton action={value()} />}</If>
        </View>
      </View>
    </Popover>
  );
  return (
    <View class="min-w-0 flex-1 flex-row items-center gap-1">
      <View class="min-w-0 flex-1">{popup()}</View>
      <If when={action()}>{(value) => <CapsuleButton action={value()} inline />}</If>
    </View>
  );
}

const dismissed = persisted("version-skew-dismissals", [], strings);

const noticeKey = (machine: UpdateMachineView) => JSON.stringify([machine.envId, machine.current, updates().appVersion]);

export function SidebarVersionNotice(props: { closeDrawer: () => void }) {
  const stale = () => updates().machines.find((machine) => machine.mismatch && !dismissed().includes(noticeKey(machine)));
  return (
    <If when={stale()}>
      {(machine) => (
        <View testID="updates-version-skew" class="gap-1 px-2 pb-1.5">
          <Txt size="small" tone="warning">{t("updates.versionSkew", {
            machine: updateMachineName(machine().envId, machine().label),
            server: machine().current ?? "—", client: updates().appVersion,
          })}</Txt>
          <View class="flex-row flex-wrap gap-1">
            <Button label={t("updates.check")} onPress={() => {
              props.closeDrawer();
              openUpdates();
            }} />
            <Button testID="updates-dismiss-skew" label={t("updates.dismiss")} onPress={() => dismissed.update((keys) => [...keys.slice(-63), noticeKey(machine())])} />
          </View>
        </View>
      )}
    </If>
  );
}

export function SidebarUpdate(props: { closeDrawer: () => void }) {
  return (
    <>
      <If when={!visibleRun() && updateNoticeShown()}>
        <IconButton
          testID="sidebar-updates"
          icon="arrow-down"
          badge
          label={t("updates.everything")}
          tooltip={<Tip label={t("updates.everything")} placement="top" />}
          onPress={() => {
            props.closeDrawer();
            openUpdates();
          }}
        />
      </If>
      <View class="min-w-0 flex-1 flex-row justify-end">
        <If when={visibleRun()}>{(run) => <ProgressCapsule run={run()} />}</If>
      </View>
    </>
  );
}
