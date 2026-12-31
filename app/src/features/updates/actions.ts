import { openUrl } from "nsh";
import { t } from "nsh/i18n";
import { joinParts, tn } from "../../i18n/format";
import { task } from "../../lib/reactive";
import { confirmAndRun } from "../../shared/confirm";
import { reportAsync } from "../../shared/feedback";
import { checkUpdates, currentUpdates, installUpdates, retryUpdates, startUpdates, updateAgents, updateBusy, updates } from "../../store/updates";
import type { IconName } from "../../ui/icons";
import { checkingUpdates, manualApp, visibleUpdateRun } from "./progress";
import { updateMachineName } from "./presentation";

export const requestUpdates = task(async () => {
  if (updateBusy()) return;
  const plan = updates();
  if (plan.hasUpdates) await reportAsync(startUpdates(plan.updateKeys));
});

export function updateProviders(envId?: string, agentId?: string): Promise<void> {
  return reportAsync(updateAgents(envId ?? null, agentId ?? null));
}

const install = task(async (id: number) => {
  const view = currentUpdates();
  const run = view.run;
  if (!run || run.id !== id || run.phase !== "ready") return;
  if (run.interrupted > 0) {
    const restarting = new Set(run.restartIds);
    const names = view.machines.filter(machine => machine.running > 0 && restarting.has(machine.envId))
      .map((machine) => updateMachineName(machine.envId, machine.label));
    await confirmAndRun({
      title: t("updates.restartTitle"),
      target: { icon: "laptop", name: joinParts(names) || t("settings.about.product") },
      body: tn("updates.interrupted", run.interrupted),
      action: t("updates.restartAnyway"),
      destructive: true,
    }, () => installUpdates(id, run.interrupted));
    return;
  }
  await reportAsync(installUpdates(id, run.interrupted));
});

export type UpdateAction = { label: string; icon: IconName; press?: () => void; busy?: boolean; main?: boolean };

export const updateLabels = () => [
  t("updates.restartAndUpdate"), t("updates.retry"), t("updates.updating"), t("updates.check"), t("updates.updateAll"), t("updates.openDownload"),
];

export function updateAction(): UpdateAction {
  const run = visibleUpdateRun();
  if (run?.phase === "ready") return { label: t("updates.restartAndUpdate"), icon: "refresh", main: true, press: () => void install(run.id) };
  if (run?.phase === "finished") return { label: t("updates.retry"), icon: "refresh", main: true, press: () => void reportAsync(retryUpdates(run.id)) };
  if (run) return { label: t("updates.updating"), icon: "arrow-down", main: true, busy: true };
  if (checkingUpdates()) return { label: t("updates.check"), icon: "refresh", busy: true };
  if (updates().hasUpdates) return { label: t("updates.updateAll"), icon: "arrow-down", main: true, press: () => void requestUpdates() };
  const url = manualApp();
  if (url) return { label: t("updates.openDownload"), icon: "external", main: true, press: () => void openUrl(url) };
  return { label: t("updates.check"), icon: "refresh", press: () => checkUpdates() };
}
