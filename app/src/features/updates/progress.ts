import { computed, signal } from "nsh";
import { t } from "nsh/i18n";
import { formatDuration, joinDots, tn } from "../../i18n/format";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { updates } from "../../store/updates";
import { LOCAL } from "../../store/session";
import type { UpdateMachineView, UpdateProgress, UpdateRunView } from "../../store/types";
import { busyStatus, errorStatus, type Status } from "../../ui/Status";
import { machineNotice } from "./notice";
import { checkFailure, localFirst, progressText, skipText, updateFailure, updateMachineName } from "./presentation";

export type RunMachine = UpdateRunView["machines"][number];

const SLOW_AFTER = 180_000;

export const visibleUpdateRun = () => {
  const run = updates().run;
  return run && (run.phase !== "finished" || run.failed) ? run : undefined;
};

export const checkingUpdates = () => updates().loadingApp;

const machineCount = computed(() => updates().machines.filter(machineNotice).length);

export const manualApp = () => {
  const view = updates();
  return view.appTarget && !view.appCanInstall ? view.appUrl ?? undefined : undefined;
};

export const noticeTargets = computed(() => {
  const view = updates();
  const machines = machineCount();
  return [
    view.appTarget && (view.appCanInstall || view.appUrl) ? t("updates.summaryApp", { version: view.appTarget }) : "",
    machines ? tn("updates.summaryMachines", machines) : "",
  ].filter(Boolean);
});

export const updateSummary = () => joinDots(noticeTargets());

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

type Step = { progress: UpdateProgress; percent?: number | null; startedAt?: number; failure?: string };

const machineStep = (row: RunMachine): Step => ({ ...row, failure: row.daemonError ? updateFailure(row.daemonError) : undefined });

const settled = (step: Step) => step.progress === "ready" || step.progress === "done";

function appStep(run: UpdateRunView): Step {
  if (run.appError) return { progress: "failed", failure: updateFailure(run.appError) };
  if (run.phase === "finished") return { progress: "done" };
  if (run.phase === "installing") return { progress: run.machines.every((row) => row.progress === "done" || row.progress === "failed") ? "restarting" : "waiting" };
  return run.appReady ? { progress: "ready" } : { progress: "downloading", percent: run.appPercent };
}

function runSteps(run: UpdateRunView): Step[] {
  const app = run.appTarget && run.machines.every((row) => row.envId !== LOCAL) ? [appStep(run)] : [];
  return [...app, ...run.machines.map(machineStep)];
}

function stepStatus(step: Step, now: number): Status {
  const text = progressText(step.progress);
  if (step.progress === "failed") return { tone: "error", text: step.failure ?? text };
  if (step.progress !== "downloading" && step.progress !== "restarting") return { tone: "neutral", text };
  const elapsed = step.startedAt == null ? 0 : now - step.startedAt;
  if (elapsed >= SLOW_AFTER) return { tone: "warning", text: t("updates.slow", { status: text, time: formatDuration(elapsed) }) };
  return withPercent(text, step.percent);
}

const withPercent = (text: string, percent?: number | null): Status => percent == null
  ? busyStatus(text)
  : { tone: "busy", text: joinDots([text, t("updates.percent", { percent })]), percent };

export function runStatus(run: UpdateRunView, now: number): Status {
  const steps = runSteps(run);
  const [only] = steps;
  const failed = steps.filter((step) => step.progress === "failed").length;
  const line = (status: Status): Status => ({ ...status, testID: "updates-run-line" });
  if (run.phase === "ready" && run.interrupted) return line({ tone: "warning", text: tn("updates.interrupts", run.interrupted) });
  if (only && steps.length === 1) {
    if (run.phase === "installing" && only.progress !== "restarting") return line(busyStatus(progressText("restarting")));
    return line(stepStatus(only.progress === "waiting" ? { ...only, progress: "downloading" } : only, now));
  }
  if (failed && (run.phase === "ready" || run.phase === "finished")) return line({ tone: "error", text: tn("updates.machinesFailed", failed) });
  const count = { done: steps.filter(settled).length, total: steps.length };
  if (run.phase === "installing") {
    return line({ tone: "neutral", text: t("updates.progressUpdated", { ...count, done: steps.filter((step) => step.progress === "done").length }) });
  }
  const [downloading, another] = steps.filter((step) => step.progress === "downloading");
  const { text } = withPercent(t("updates.progressReady", count), another ? null : downloading?.percent);
  return line({ tone: "neutral", text });
}

export function updateStatus(now: number): Status | null {
  const run = visibleUpdateRun();
  if (run) return runStatus(run, now);
  if (checkingUpdates()) return busyStatus(t("updates.checking"), { testID: "updates-checking" });
  const failure = checkFailure(updates());
  return failure ? errorStatus(failure, { testID: "updates-check-failed" }) : null;
}

export function panelStatus(now: number, rows: UpdateRow[]): Status | null {
  const run = visibleUpdateRun();
  const status = updateStatus(now);
  if (!status || run?.phase === "ready" && status.tone === "neutral") return null;
  return run && run.phase !== "ready" && rows.length > 0 && runSteps(run).length === 1 ? null : status;
}

export type UpdateRow = { id: string; name: string; status: Status };

export function updateRows(now: number): UpdateRow[] {
  const view = updates();
  const run = visibleUpdateRun();
  const running = new Map(run?.machines.map((row) => [row.envId, row]));
  const isApp = (machine: UpdateMachineView) => machine.envId === LOCAL && !!view.appTarget && view.appCanInstall;
  const status = (machine: UpdateMachineView): Status => {
    const active = running.get(machine.envId);
    if (active) return stepStatus(machineStep(active), now);
    if (run && isApp(machine)) return stepStatus(appStep(run), now);
    if (machine.skip && !isApp(machine)) return { tone: "neutral", text: skipText(machine) };
    const version = isApp(machine) ? view.shellVersion : machine.current ?? "";
    return { tone: "neutral", text: machine.running > 0 ? tn("updates.running", machine.running) : version };
  };
  const included = localFirst(view.machines.filter((machine) => isApp(machine) || machineNotice(machine) || running.has(machine.envId)));
  const rows = included.length ? [...included, ...view.machines.filter((machine) => machine.leftOut)] : [];
  if (rows.every((machine) => isApp(machine) && !running.has(machine.envId))) return [];
  return rows.map((machine) => ({ id: machine.envId, name: updateMachineName(machine.envId, machine.label), status: status(machine) }));
}
