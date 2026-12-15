import { t } from "nsh/i18n";
import { joinParts, tn } from "../../i18n/format";
import { dismissUpdates, onUpdateRunFinished, type AppUpgrade } from "../../store/updates";
import type { UpdateRunView } from "../../store/types";
import { showToast } from "../../ui/Toast";
import { updateFailure, updateMachineName } from "./presentation";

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

function runResult(run: UpdateRunView): string {
  if (run.failed) return run.agentsUpdated || run.daemonsUpdated || run.desktopsUpdated ? t("updates.partial") : t("updates.progress.failed");
  if (run.postponed) return t("updates.postponed");
  if (run.appTarget) return t("updates.appInstalled", { version: run.appTarget });
  if (run.desktopsUpdated) {
    const targets = joinParts([
      tn("updates.resultDesktops", run.desktopsUpdated),
      ...(run.agentsUpdated ? [tn("updates.resultAgents", run.agentsUpdated)] : []),
      ...(run.daemonsUpdated ? [tn("updates.resultDaemons", run.daemonsUpdated)] : []),
    ]);
    return t("updates.resultUpdated", { targets });
  }
  if (run.agentsUpdated && run.daemonsUpdated) {
    return t("updates.resultMixed", {
      agents: tn("updates.resultAgents", run.agentsUpdated),
      environments: tn("updates.resultDaemons", run.daemonsUpdated),
    });
  }
  if (run.agentsUpdated) return t("updates.resultUpdated", { targets: tn("updates.resultAgents", run.agentsUpdated) });
  if (run.daemonsUpdated) return t("updates.resultUpdated", { targets: tn("updates.resultDaemons", run.daemonsUpdated) });
  return run.detached ? t("updates.detached") : t("updates.nothingInstalled");
}

export function announceUpgrade(upgrade: AppUpgrade) {
  if (!upgrade.verified) {
    showToast(() => t("updates.failure.wrongAppVersion"), { tone: "error" });
    return;
  }
  showToast(() => t("updates.appInstalled", { version: upgrade.version }), { tone: "success" });
  if (!upgrade.failed) return;
  const detail = upgrade.failures.length ? () => joinParts(upgrade.failures) : undefined;
  showToast(() => t("updates.partial"), { key: failureToast, tone: "error", detail });
}

export function watchUpdateResults() {
  onUpdateRunFinished((run) => {
    if (run.failed) {
      showToast(() => runResult(run), { key: failureToast, tone: "error", detail: () => joinParts(runFailures(run)) });
      return;
    }
    const installed = run.agentsUpdated || run.daemonsUpdated || run.desktopsUpdated || run.appTarget;
    showToast(() => runResult(run), { tone: run.postponed || !installed ? "info" : "success" });
    dismissUpdates();
  });
}
