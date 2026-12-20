import { t } from "nsh/i18n";
import { joinParts, tn } from "../../i18n/format";
import { task } from "../../lib/reactive";
import { askConfirm } from "../../shared/confirm";
import { reportAsync } from "../../shared/feedback";
import { checkUpdates, currentUpdates, installUpdates, retryUpdates, startUpdates, updateBusy, updatePlan, updates } from "../../store/updates";
import type { UpdateSelection } from "../../store/types";
import { dismissToast } from "../../ui/Toast";
import { checkingUpdates, noticeTargets, visibleUpdateRun } from "./progress";
import { failureToast } from "./results";
import { updateMachineName } from "./presentation";

export const requestUpdates = task(async (selection: UpdateSelection = "everything", envId?: string, agentId?: string) => {
  if (updateBusy()) return;
  const plan = updatePlan(selection, envId, agentId);
  if (plan.hasUpdates) await reportAsync(startUpdates(selection, envId ?? null, agentId ?? null, plan.updateKeys));
});

const install = task(async (id: number) => {
  const view = currentUpdates();
  const run = view.run;
  if (!run || run.id !== id || run.phase !== "ready") return;
  if (run.interrupted > 0) {
    const restarting = new Set(run.restartIds);
    const names = view.machines.filter(machine => machine.running > 0 && restarting.has(machine.envId))
      .map((machine) => updateMachineName(machine.envId, machine.label));
    const accepted = await askConfirm({
      title: t("updates.restartTitle"),
      target: { icon: "laptop", name: joinParts(names) || t("settings.about.product") },
      body: tn("updates.interrupted", run.interrupted),
      action: t("updates.restartAnyway"),
      destructive: true,
    });
    if (!accepted) return;
  }
  await reportAsync(installUpdates(id, run.interrupted));
});

export function updateAction() {
  const run = visibleUpdateRun();
  if (run?.phase === "ready") return { label: t("updates.restartAndUpdate"), icon: "refresh", press: () => void install(run.id) } as const;
  if (run?.phase === "finished") return {
    label: t("updates.retry"), icon: "refresh", press: () => {
      dismissToast(failureToast);
      void reportAsync(retryUpdates(run.id));
    },
  } as const;
  if (run) return { label: t("updates.updating"), icon: "arrow-down", press: undefined } as const;
  if (checkingUpdates()) return { label: t("updates.checkingShort"), icon: "refresh", press: undefined } as const;
  if (updates().hasUpdates) return { label: t("updates.updateAll"), icon: "arrow-down", press: () => void requestUpdates() } as const;
  if (noticeTargets().length) return { label: t("updates.view"), icon: "info", press: undefined } as const;
  return { label: t("updates.check"), icon: "refresh", press: () => checkUpdates() } as const;
}
