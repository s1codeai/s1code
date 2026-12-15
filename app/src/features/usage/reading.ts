import { t } from "nsh/i18n";
import type { UsageStatus, UsageSummaryView, UsageView } from "../../store/types";
import { busyStatus, warningStatus, type Status } from "../../ui/Status";

export type UsageFigures = { now: number; days: number; summary: UsageSummaryView };
export type UsageReading = { machines: string; view: UsageView | null; figures: UsageFigures | null };

type Standing = "counted" | "waiting" | "incomplete" | "missing";

const standings: Record<UsageStatus, Standing> = {
  ready: "counted",
  loading: "waiting",
  partial: "incomplete",
  offline: "missing",
  error: "missing",
  updateRequired: "missing",
};

const machineNotes: Record<UsageStatus, () => string | undefined> = {
  ready: () => undefined,
  loading: () => undefined,
  partial: () => t("usage.machine.partial"),
  offline: () => t("settings.targetOffline"),
  error: () => t("usage.unavailable"),
  updateRequired: () => t("usage.machine.updateRequired"),
};

export function lostMachines(before: string[], after: string[]): boolean {
  return after.length < before.length && after.every((envId) => before.includes(envId));
}

export function usageMachineNote(view: UsageView | null, envId: string): string | undefined {
  const status = view?.machines.find((machine) => machine.envId === envId)?.status;
  return status && machineNotes[status]();
}

export function usageNote({ view, figures }: UsageReading, name: (envId: string) => string): Status | null {
  if (!view || !figures) return null;
  if (!view.summary) return warningStatus(t("usage.machine.previousTotals"));
  const names = (standing: Standing) => view.machines
    .filter((machine) => standings[machine.status] === standing)
    .map((machine) => name(machine.envId))
    .join(", ");
  const missing = names("missing");
  if (missing) return warningStatus(t("usage.machine.notCounted", { machines: missing }));
  const waiting = names("waiting");
  if (waiting) return busyStatus(t("usage.machine.stillReading", { machines: waiting }));
  return names("incomplete") ? warningStatus(t("usage.machine.partial")) : null;
}

export function usageProblem({ view, figures }: UsageReading): string | undefined {
  if (!view || figures) return undefined;
  return view.machines.every((machine) => machine.status === "offline") ? t("usage.offline") : t("usage.unavailable");
}
