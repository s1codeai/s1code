import { signal } from "nsh";
import { t } from "nsh/i18n";
import { later } from "../../lib/timers";
import { joinParts } from "../../i18n/format";
import { dismissUpdates, onUpdateRunFinished, type AppUpgrade } from "../../store/updates";
import type { UpdateRunView } from "../../store/types";
import { showToast } from "../../ui/Toast";
import { updateFailure, updateMachineName } from "./presentation";

export const justUpdated = signal(false);
let clearSuccess: (() => void) | undefined;

function markUpdated() {
  clearSuccess?.();
  justUpdated.set(true);
  clearSuccess = later(1500, () => justUpdated.set(false));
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

export function announceUpgrade(upgrade: AppUpgrade) {
  if (!upgrade.verified) {
    showToast(() => t("updates.failure.wrongAppVersion"), { tone: "error" });
    return;
  }
  if (!upgrade.failed) {
    markUpdated();
    return;
  }
  const detail = upgrade.failures.length ? () => joinParts(upgrade.failures) : undefined;
  showToast(() => t("updates.partial"), { key: failureToast, tone: "error", detail });
}

export function watchUpdateResults() {
  onUpdateRunFinished((run) => {
    if (run.failed) return;
    if (run.agentsUpdated || run.daemonsUpdated || run.desktopsUpdated || run.appTarget) markUpdated();
    dismissUpdates();
  });
}
