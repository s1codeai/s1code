import { batch, computed, signal } from "nsh";
import { persisted } from "../../../lib/persisted";
import { latest, watch } from "../../../lib/reactive";
import { pending } from "../../../lib/timers";
import { reportAsync } from "../../../shared/feedback";
import { targetRow } from "../navigation";
import { usageSettingsRequest } from "../../../shared/dialogs";
import { environments, settingsIn } from "../../../store/session";
import type { UsageSummaryView, UsageView } from "../../../store/types";
import { refreshUsageLimits, usageSummary } from "../../../store/workbench";
import { UsageDashboard, usageGroups, type Period, type UsageTab } from "../../usage/UsageDashboard";
import { UsageMachineFilter } from "../../usage/UsageMachineFilter";
import { selectedMachines, type UsageSelection } from "../../usage/machines";
import { historyStarts, trendSince, trendStarts } from "../../usage/usage";

const lastTab = persisted<UsageTab>("usage.tab", "summary", {
  parse: (raw) => raw === "summary" || raw === "cost" || raw === "tokens" || raw === "limits" ? raw : undefined,
  format: String,
});

export const usageRows = () => Object.values(usageGroups);

type ShownUsage = { key: string; now: number; days: number; summary: UsageSummaryView };

export function UsagePage() {
  const tab = signal(lastTab());
  const limitsOnly = computed(() => tab() === "limits");
  const showLimits = computed(() => limitsOnly() || tab() === "summary");
  const refreshAt = signal(0);
  const checking = signal(false);
  const period = signal<Period>("7");
  const view = signal<UsageView | null>(null);
  const answered = signal<ShownUsage | null>(null);
  const now = signal(Date.now());
  const failed = signal(false);
  const selection = signal<UsageSelection>(null);
  watch(() => ({ request: usageSettingsRequest(), row: targetRow() }), ({ request, row }) => {
    if (request) tab.set(request.section);
    else if (row === usageGroups.summary.id || row === usageGroups.calendar.id) tab.set("summary");
    else if (row === usageGroups.limits.id) tab.set("limits");
    else if (row === usageGroups.prices.id) tab.set("cost");
    else tab.set(row ? "tokens" : lastTab());
    selection.set(request?.envId ? new Set([request.envId]) : null);
  });
  const selected = computed(() => selectedMachines(environments(), selection()));
  const selectionKey = computed(() => JSON.stringify(selected().map((env) => env.envId).sort()));
  const shown = () => answered()?.key === selectionKey() ? answered() : null;
  const machineInputs = computed(() => JSON.stringify(selected().map((env) => [
    env.envId, env.connection, settingsIn(env.envId).usagePriceOverrides,
  ])));
  const connected = computed(() => selected().filter((env) => env.connection === "online").map((env) => env.envId).sort());
  const activeMachines = computed(() => showLimits() ? JSON.stringify(connected()) : "");
  const tick = pending();
  const reload = latest();
  const readLimits = (fresh: boolean) => {
    const current = reload();
    const ids = connected();
    now.set(Date.now());
    checking.set(ids.length > 0);
    void Promise.all(ids.map((id) => reportAsync(refreshUsageLimits(id, fresh)))).finally(() => {
      if (current()) {
        checking.set(false);
        now.set(Date.now());
      }
    });
  };
  watch(activeMachines, (key) => {
    if (!key) return;
    readLimits(false);
    tick.every(60_000, () => {
      if (!checking()) readLimits(false);
      if (tab() === "summary" && !view()?.machines.some((row) => row.status === "loading")) {
        refreshAt.set(Date.now());
      }
    });
    return () => {
      tick.cancel();
      reload();
      checking.set(false);
    };
  });
  const requested = signal("");
  const load = latest();
  watch(() => limitsOnly() ? "" : JSON.stringify([period(), machineInputs(), refreshAt()]), (key) => {
    if (key) requested.set(key);
  });
  watch(requested, (request) => {
    if (!request) return;
    const days = Number(period());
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
      tab={tab()}
      onTab={(next) => {
        if (tab() === next) return;
        lastTab.set(next);
        tab.set(next);
      }}
      checking={checking()}
      onRefresh={() => {
        if (showLimits()) readLimits(true);
        if (!limitsOnly()) refreshAt.set(Date.now());
      }}
      machines={selected()}
      filter={environments().length > 1 ? (
        <UsageMachineFilter
          machines={environments()}
          selected={selected()}
          allSelected={selection() === null}
          view={limitsOnly() ? null : view()}
          limits={limitsOnly()}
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
