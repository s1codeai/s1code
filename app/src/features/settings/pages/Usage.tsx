import { batch, computed, signal } from "nsh";
import { latest, watch } from "../../../lib/reactive";
import { usageSettingsRequest } from "../../../shared/dialogs";
import { environments, settingsIn } from "../../../store/session";
import type { UsageSummaryView, UsageView } from "../../../store/types";
import { usageSummary } from "../../../store/workbench";
import { UsageDashboard, usageGroups, type Period } from "../../usage/UsageDashboard";
import { UsageMachineFilter } from "../../usage/UsageMachineFilter";
import { selectedMachines, type UsageSelection } from "../../usage/machines";
import { historyStarts, trendSince, trendStarts } from "../../usage/usage";

export const usageRows = () => Object.values(usageGroups);

type ShownUsage = { key: string; now: number; days: number; summary: UsageSummaryView };

export function UsagePage() {
  const period = signal<Period>("7");
  const view = signal<UsageView | null>(null);
  const answered = signal<ShownUsage | null>(null);
  const now = signal(Date.now());
  const failed = signal(false);
  const selection = signal<UsageSelection>(null);
  watch(usageSettingsRequest, (request) => {
    selection.set(request?.envId ? new Set([request.envId]) : null);
  });
  const selected = computed(() => selectedMachines(environments(), selection()));
  const selectionKey = computed(() => JSON.stringify(selected().map((env) => env.envId).sort()));
  const shown = () => answered()?.key === selectionKey() ? answered() : null;
  const machineInputs = computed(() => JSON.stringify(selected().map((env) => [
    env.envId, env.connection, settingsIn(env.envId).usagePriceOverrides,
  ])));
  const load = latest();
  watch(() => ({ days: Number(period()), inputs: machineInputs() }), ({ days }) => {
    const fresh = load();
    const at = Date.now();
    const ids = selected().map((env) => env.envId);
    const key = selectionKey();
    now.set(at);
    view.set(null);
    failed.set(false);
    if (ids.length === 0) return;
    const since = trendSince(at, days);
    function show(next: UsageView) {
      batch(() => {
        view.set(next);
        if (next.summary) answered.set({ key, now: at, days, summary: next.summary });
        else if (!next.machines.some((machine) => machine.status === "loading")) answered.set(null);
      });
    }
    usageSummary(ids, since, trendStarts(since, at, days === 1), historyStarts(at), (next) => {
      if (fresh()) show(next);
    }).then((next) => {
      if (!fresh()) return;
      load();
      show(next);
    }).catch(() => {
      if (!fresh()) return;
      batch(() => {
        failed.set(true);
        if (!view()?.summary) answered.set(null);
      });
    });
    return () => { if (fresh()) load(); };
  });
  return (
    <UsageDashboard
      machines={selected()}
      filter={environments().length > 1 ? (
        <UsageMachineFilter
          machines={environments()}
          selected={selected()}
          allSelected={selection() === null}
          view={view()}
          onChange={(next) => selection.set(next)}
        />
      ) : undefined}
      view={view()}
      shown={shown()}
      now={now()}
      period={period()}
      failed={failed()}
      onPeriod={(next) => period.set(next)}
    />
  );
}
