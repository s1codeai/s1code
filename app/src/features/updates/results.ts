import { signal } from "nsh";
import { t } from "nsh/i18n";
import { later } from "../../lib/timers";
import { dismissUpdates, onUpdateRunFinished, type AppUpgrade } from "../../store/updates";
import type { UpdateRunView } from "../../store/types";
import { updateFailure, updateMachineName } from "./presentation";

export const justUpdated = signal(false);
let clearSuccess: (() => void) | undefined;

function markUpdated() {
  clearSuccess?.();
  justUpdated.set(true);
  clearSuccess = later(1500, () => justUpdated.set(false));
}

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
    console.error("The app restarted without the expected version", upgrade.version);
    return;
  }
  if (upgrade.failed) console.error("The update finished with failures", upgrade.failures);
  else markUpdated();
}

export function watchUpdateResults() {
  onUpdateRunFinished((run) => {
    if (run.failed) return;
    if (run.agentsUpdated || run.daemonsUpdated || run.desktopsUpdated || run.appTarget) markUpdated();
    dismissUpdates();
  });
}
