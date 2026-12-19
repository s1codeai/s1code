import { batch, cleanup, computed, signal } from "nsh";
import { t } from "nsh/i18n";
import { rememberRecent } from "../../../lib/collections";
import { persisted } from "../../../lib/persisted";
import { latest, task, watch } from "../../../lib/reactive";
import { pending } from "../../../lib/timers";
import { report, reportAsync } from "../../../shared/feedback";
import { targetRow } from "../navigation";
import { SettingsScope, settingsMachineChoice } from "../SettingsScope";
import { usageSettingsRequest } from "../../../shared/dialogs";
import { hasPermission, isInterrupted, settingsIn } from "../../../store/session";
import type { UsageView } from "../../../store/types";
import { refreshUsageLimits, usageSummary } from "../../../store/workbench";
import { isNarrow } from "../../../ui/layout";
import { pressedSlot } from "../../../ui/failure";
import { targetMachines } from "../../environments/target";
import { UsageDashboard, usageGroups, type Period, type UsageTab } from "../../usage/UsageDashboard";
import { lostMachines, usageMachineNote, type UsageReading } from "../../usage/reading";
import { historyStarts, trendSince, trendStarts } from "../../usage/usage";

const lastTab = persisted<UsageTab>("usage.tab", "summary", {
  parse: (raw) => raw === "summary" || raw === "cost" || raw === "tokens" || raw === "limits" ? raw : undefined,
  format: String,
});

export const usageRows = () => Object.values(usageGroups);

const CHECK_EVERY_MS = 60_000;
const SHOW_PARTIAL_AFTER_MS = 1_500;
const DIM_AFTER_MS = 400;

const recent = new Map<string, UsageReading>();
const checked = signal<readonly string[]>([]);

export function UsagePage() {
  const tab = signal(lastTab());
  const limitsOnly = computed(() => tab() === "limits");
  const showLimits = computed(() => limitsOnly() || tab() === "summary");
  const period = signal<Period>("7");
  const now = signal(Date.now());
  watch(() => ({ request: usageSettingsRequest(), row: targetRow() }), ({ request, row }) => {
    if (request) tab.set(request.section);
    else if (row === usageGroups.summary.id || row === usageGroups.calendar.id) tab.set("summary");
    else if (row === usageGroups.limits.id) tab.set("limits");
    else if (row === usageGroups.prices.id) tab.set("cost");
    else tab.set(row ? "tokens" : lastTab());
  });

  const machines = computed(targetMachines);
  const machineKey = computed(() => JSON.stringify(machines().map((env) => env.envId).sort()));
  const reachable = computed(() => machines().filter((env) => !isInterrupted(env.envId)));
  const online = computed(() => {
    const ready = reachable().every((env) => env.connection === "online");
    return ready ? JSON.stringify(reachable().map((env) => env.envId).sort()) : "";
  });

  async function readLimits(fresh: boolean) {
    const ids = reachable().map((env) => env.envId).filter((id) => hasPermission(id, "providersManage"));
    now.set(Date.now());
    await Promise.all(ids.map((envId) => {
      const reply = refreshUsageLimits(envId, fresh);
      return fresh ? reportAsync(reply) : reply.catch(() => undefined);
    }));
    batch(() => {
      checked.set([...new Set([...checked(), ...ids])]);
      now.set(Date.now());
    });
  }

  const reading = signal<UsageReading>({ machines: "", view: null, figures: null });
  const dimmed = signal(false);
  const load = latest();
  const hold = pending();
  const dim = pending();
  let shown = "";
  async function readUsage(): Promise<UsageView | null> {
    const current = load();
    const at = Date.now();
    const days = Number(period());
    const ids = machines().map((env) => env.envId);
    const scope = machineKey();
    const key = JSON.stringify([scope, days, new Date(at).toDateString()]);
    const read = (view: UsageView): UsageReading => {
      const before = reading().figures;
      const kept = before?.days === days ? before : null;
      return { machines: scope, view, figures: view.summary ? { now: at, days, summary: view.summary } : kept };
    };
    const show = (view: UsageView) => {
      dim.cancel();
      batch(() => {
        dimmed.set(false);
        reading.set(read(view));
      });
    };
    const saved = recent.get(key);
    now.set(at);
    if (saved && key !== shown) reading.set(saved);
    else if (reading().machines !== scope) reading.set({ machines: scope, view: null, figures: null });
    shown = key;
    const figures = reading().figures;
    if (figures && figures.days !== days) dim.after(DIM_AFTER_MS, () => dimmed.set(true));
    else {
      dim.cancel();
      dimmed.set(false);
    }
    let partial: UsageView | null = null;
    hold.after(SHOW_PARTIAL_AFTER_MS, () => {
      if (partial) show(partial);
    });
    const since = trendSince(at, days);
    const answer = await usageSummary(ids, since, trendStarts(since, at, days === 1), historyStarts(at), (next) => {
      if (!current() || saved || !next.summary) return;
      partial = next;
      if (!hold.waiting()) show(next);
    }).catch((): UsageView => ({ summary: null, machines: ids.map((envId) => ({ envId, status: "error" })), duplicateSources: [] }));
    if (answer.summary) rememberRecent(recent, key, read(answer), 8);
    if (!current()) return null;
    load();
    hold.cancel();
    show(answer);
    return answer;
  }
  cleanup(load);

  const poll = task(() => Promise.all([readLimits(false), tab() === "summary" ? readUsage() : null]));
  const tick = pending();
  watch(() => showLimits() ? online() : "", (ready) => {
    if (!ready) return;
    void readLimits(false);
    tick.every(CHECK_EVERY_MS, () => void poll());
    return tick.cancel;
  });

  const wanted = computed(() => JSON.stringify([period(), machines().map((env) => [
    env.envId, settingsIn(env.envId).usagePriceOverrides,
  ])]));
  let asked = { wanted: "", machines: [] as string[] };
  watch(() => ({ wanted: wanted(), ready: !limitsOnly() && online() }), (next) => {
    if (!next.ready) return;
    const before = asked;
    asked = { wanted: next.wanted, machines: reachable().map((env) => env.envId) };
    if (before.wanted !== asked.wanted || !lostMachines(before.machines, asked.machines)) void readUsage();
  });

  const refresh = task(async () => {
    const slot = pressedSlot();
    const [answer] = await Promise.all([limitsOnly() ? null : readUsage(), showLimits() ? readLimits(true) : null]);
    if (answer && !answer.summary) report({ ok: false }, () => t("usage.unavailable"), slot);
  });

  return (
    <UsageDashboard
      tab={tab()}
      onTab={(next) => {
        if (tab() === next) return;
        lastTab.set(next);
        tab.set(next);
      }}
      scope={settingsMachineChoice() ? (
        <SettingsScope
          bare={isNarrow()}
          machineTestID="usage-machine"
          everyMachine={{ note: reading().view?.duplicateSources.length ? t("usage.machine.duplicates") : undefined }}
          machineNote={(envId) => usageMachineNote(reading().view, envId)}
        />
      ) : undefined}
      machines={machines()}
      reachable={reachable()}
      reading={reading()}
      dimmed={dimmed()}
      limitsLoading={reachable().some((env) => hasPermission(env.envId, "providersManage") && !checked().includes(env.envId))}
      refreshing={refresh.busy()}
      onRefresh={() => void refresh()}
      now={now()}
      period={period()}
      onPeriod={(next) => period.set(next)}
    />
  );
}
