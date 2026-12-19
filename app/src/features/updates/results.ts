import { signal } from "nsh";
import { t } from "nsh/i18n";
import { later } from "../../lib/timers";
import { joinParts, tn } from "../../i18n/format";
import { dismissUpdates, onUpdateRunFinished, onUpdateRunStarted, updates, type AppUpgrade } from "../../store/updates";
import type { UpdateRunView } from "../../store/types";
import { showToast } from "../../ui/Toast";
import { updateFailure, updateMachineName } from "./presentation";

export type UpdatedNotice = { label: () => string; version?: string; notes?: string };
export type WhatsNew = { version?: string; notes: string };

const NOTICE_TIME = 6000;
export const updatedNotice = signal<UpdatedNotice | null>(null);
export const whatsNew = signal<WhatsNew | null>(null);
let expire: (() => void) | undefined;

export function dismissUpdated() {
  expire?.();
  expire = undefined;
  updatedNotice.set(null);
}

function announceUpdated(notice: UpdatedNotice) {
  dismissUpdated();
  const notes = notice.notes?.trim() || undefined;
  updatedNotice.set({ ...notice, notes });
  if (!notes) expire = later(NOTICE_TIME, dismissUpdated);
}

export function openWhatsNew() {
  const notice = updatedNotice();
  if (!notice?.notes) return;
  whatsNew.set({ version: notice.version, notes: notice.notes });
  dismissUpdated();
}

export const failureToast = "update-failure";

export function runFailures(run: UpdateRunView): string[] {
  const machines = run.machines.flatMap((row) => {
    const machine = updateMachineName(row.envId, row.label);
    return [row.daemonError, row.agentError].flatMap((failure) => (
      failure ? [t("updates.resultDetail", { machine, failure: updateFailure(failure) })] : []
    ));
  });
  const app = run.appError
    ? [t("updates.resultDetail", { machine: t("settings.about.product"), failure: updateFailure(run.appError) })]
    : [];
  return [...machines, ...app];
}

function failureTitle(run: UpdateRunView): string {
  return run.agentsUpdated || run.daemonsUpdated || run.desktopsUpdated ? t("updates.partial") : t("updates.progress.failed");
}

function installedLabel(run: UpdateRunView): string {
  if (run.appTarget) return t("updates.updatedTo", { version: run.appTarget });
  const environments = run.desktopsUpdated + run.daemonsUpdated;
  if (run.agentsUpdated && environments) {
    return t("updates.resultMixed", {
      agents: tn("updates.resultAgents", run.agentsUpdated),
      environments: tn("updates.resultEnvironments", environments),
    });
  }
  return t("updates.resultUpdated", {
    targets: run.agentsUpdated ? tn("updates.resultAgents", run.agentsUpdated) : tn("updates.resultEnvironments", environments),
  });
}

export function announceUpgrade(upgrade: AppUpgrade) {
  if (!upgrade.verified) {
    showToast(() => t("updates.failure.wrongAppVersion"), { tone: "error" });
    return;
  }
  announceUpdated({ label: () => t("updates.updatedTo", { version: upgrade.version }), version: upgrade.version, notes: upgrade.notes });
  if (!upgrade.failed) return;
  const detail = upgrade.failures.length ? () => joinParts(upgrade.failures) : undefined;
  showToast(() => t("updates.partial"), { key: failureToast, tone: "error", detail });
}

export function watchUpdateResults() {
  onUpdateRunStarted(dismissUpdated);
  onUpdateRunFinished((run) => {
    if (run.failed) {
      showToast(() => failureTitle(run), { key: failureToast, tone: "error", detail: () => joinParts(runFailures(run)) });
      return;
    }
    if (run.appTarget || run.agentsUpdated || run.daemonsUpdated || run.desktopsUpdated) {
      const notes = run.appTarget ? updates().appNotes : undefined;
      announceUpdated({ label: () => installedLabel(run), version: run.appTarget ?? undefined, notes: notes ?? undefined });
    } else {
      showToast(() => run.detached ? t("updates.detached") : t("updates.nothingInstalled"));
    }
    dismissUpdates();
  });
}
