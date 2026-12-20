import { computed, signal } from "nsh";
import { t } from "nsh/i18n";
import { formatDuration, joinDots, joinParts, tn } from "../../i18n/format";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { updates } from "../../store/updates";
import type { UpdateRunView } from "../../store/types";
import type { Status } from "../../ui/Status";
import { machineNotice } from "./notice";
import { appUpdateLabel, progressText, updateMachineName } from "./presentation";
import { runFailures } from "./results";

export type RunMachine = UpdateRunView["machines"][number];

const SLOW_AFTER = 180_000;

export const visibleUpdateRun = () => {
  const run = updates().run;
  return run && (run.phase !== "finished" || run.failed) ? run : undefined;
};

export const checkingUpdates = () => updates().loadingAgents || updates().loadingApp;

const machineCount = computed(() => updates().machines.filter(machineNotice).length);

export const noticeTargets = computed(() => {
  const view = updates();
  const machines = machineCount();
  return [
    view.appTarget && (view.appCanInstall || view.appUrl) ? t("updates.noticeVersion", { item: appUpdateLabel(view), version: view.appTarget }) : "",
    machines ? tn("updates.summaryMachines", machines) : "",
    view.hasAgents ? t("updates.providers") : "",
  ].filter(Boolean);
});

export function updateSummary(): string {
  const view = updates();
  const app = view.appTarget && (view.appCanInstall || view.appUrl)
    ? [view.appKind === "package" || view.appShell
      ? t("updates.noticeVersion", { item: appUpdateLabel(view), version: view.appTarget })
      : t("updates.summaryApp", { version: view.appTarget })]
    : [];
  const machines = machineCount();
  const agents = view.machines.flatMap((machine) => machine.agents.filter((agent) => agent.oneClick));
  const providers = agents.length > 2
    ? [tn("updates.resultAgents", agents.length)]
    : agents.map((agent) => `${agent.name} ${agent.latest ?? ""}`.trim());
  return joinDots([...app, ...(machines ? [tn("updates.summaryMachines", machines)] : []), ...providers]);
}

export function activeMachines(run: UpdateRunView): RunMachine[] {
  return run.machines.filter((row) => row.progress !== "done" && row.progress !== "failed" && row.progress !== "ready");
}

export function runClock() {
  const now = signal(Date.now());
  const clock = pending();
  const phase = computed(() => visibleUpdateRun()?.phase);
  watch(phase, (value) => {
    if (!value || value === "finished" || value === "ready") return;
    now.set(Date.now());
    clock.every(1_000, () => now.set(Date.now()));
    return clock.cancel;
  });
  return now;
}

export function slowMachine(run: UpdateRunView, now: number): RunMachine | undefined {
  return run.machines.find((row) => (
    row.progress === "agents" || row.progress === "downloading" || row.progress === "restarting"
  ) && now - row.startedAt >= SLOW_AFTER);
}

export function runLabel(run: UpdateRunView, now: number, slow?: RunMachine): string {
  if (run.phase === "ready") return run.interrupted ? tn("updates.interrupted", run.interrupted) : t("updates.ready");
  if (run.phase === "installing") {
    const active = activeMachines(run);
    if (active.some((row) => row.progress === "agents")) return progressText("agents");
    return progressText("restarting");
  }
  if (slow) return updateMachineName(slow.envId, slow.label);
  if (run.phase === "updating") {
    const active = activeMachines(run).filter((row) => row.progress !== "waiting");
    const [first] = active;
    if (first && active.length === 1) return progressText(first.progress);
    if (first && active.every((row) => row.progress === "agents")) return progressText("agents");
    if (!active.length && run.appTarget) return progressText("downloading");
    return t("updates.progressCount", { done: run.machines.filter((row) => row.progress === "ready").length, total: run.machines.length });
  }
  const failed = run.machines.filter((row) => row.progress === "failed");
  const [only] = failed;
  if (only && failed.length === 1) return t("updates.machineFailed", { machine: updateMachineName(only.envId, only.label) });
  if (failed.length > 1) return t("updates.machinesFailed", { count: failed.length });
  return t("updates.progress.failed");
}

export function runPercent(run: UpdateRunView): number | undefined {
  if (run.phase !== "updating") return undefined;
  const active = activeMachines(run).filter((row) => row.progress !== "waiting");
  if (active.length === 0) return run.appPercent ?? undefined;
  const [only] = active;
  return active.length === 1 && only?.progress === "downloading" ? only.percent ?? undefined : undefined;
}

export function runText(run: UpdateRunView, now: number, slow?: RunMachine): string {
  const label = runLabel(run, now, slow);
  const percent = runPercent(run);
  return percent == null ? label : `${label} ${t("list.dot")} ${t("updates.percent", { percent })}`;
}

export function runStatus(run: UpdateRunView, now: number): Status {
  const slow = slowMachine(run, now);
  if (run.phase === "finished") {
    return { tone: "error", text: joinParts(runFailures(run)) || runLabel(run, now), testID: "updates-run-line" };
  }
  if (slow) {
    return {
      tone: "warning",
      text: t("updates.slow", { status: progressText(slow.progress), time: formatDuration(now - slow.startedAt) }),
      testID: "updates-run-line",
    };
  }
  if (run.phase === "ready") return { tone: run.interrupted ? "warning" : "neutral", text: runLabel(run, now), testID: "updates-run-line" };
  return { tone: "busy", text: runText(run, now), percent: runPercent(run), testID: "updates-run-line" };
}
