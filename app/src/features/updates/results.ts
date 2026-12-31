import { signal } from "nsh";
import { t } from "nsh/i18n";
import { logProblem, logShownFailure } from "../../lib/problems";
import { later } from "../../lib/timers";
import { tn } from "../../i18n/format";
import { dismissUpdates, onUpdateRunFinished, onUpdateRunStarted, updates, type AppUpgrade } from "../../store/updates";
import type { UpdateRunView } from "../../store/types";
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

export function runFailures(run: UpdateRunView): string[] {
  const machines = run.machines.flatMap((row) => {
    const machine = updateMachineName(row.envId, row.label);
    return row.daemonError ? [t("updates.resultDetail", { machine, failure: updateFailure(row.daemonError) })] : [];
  });
  const app = run.appError
    ? [t("updates.resultDetail", { machine: t("settings.about.product"), failure: updateFailure(run.appError) })]
    : [];
  return [...machines, ...app];
}

function installedLabel(run: UpdateRunView): string {
  if (run.appTarget) return t("updates.updatedTo", { version: run.appTarget });
  return t("updates.resultUpdated", { targets: tn("updates.resultEnvironments", run.desktopsUpdated + run.daemonsUpdated) });
}

export function announceUpgrade(upgrade: AppUpgrade) {
  if (!upgrade.verified) {
    logProblem("The app restarted without the expected version", upgrade.version);
    return;
  }
  announceUpdated({ label: () => t("updates.updatedTo", { version: upgrade.version }), version: upgrade.version, notes: upgrade.notes });
  if (upgrade.failed) logShownFailure("The update finished with failures", upgrade.failures);
}

export function watchUpdateResults() {
  onUpdateRunStarted(dismissUpdated);
  onUpdateRunFinished((run) => {
    if (run.failed) return;
    if (run.appTarget || run.daemonsUpdated || run.desktopsUpdated) {
      const notes = run.appTarget ? updates().appNotes : undefined;
      announceUpdated({ label: () => installedLabel(run), version: run.appTarget ?? undefined, notes: notes ?? undefined });
    }
    dismissUpdates();
  });
}
