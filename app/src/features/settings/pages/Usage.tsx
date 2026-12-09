import { computed, signal } from "nsh";
import { latest, watch } from "../../../lib/reactive";
import { agentsIn, environmentOf, settingsIn } from "../../../store/session";
import type { UsageSummaryView } from "../../../store/types";
import { usageSummary } from "../../../store/workbench";
import { settingsTarget } from "../../environments/target";
import { UsageDashboard, usageGroups, type Period } from "../../usage/UsageDashboard";
import { historyStarts, trendSince, trendStarts } from "../../usage/usage";
import { EnvironmentTarget } from "../EnvironmentTarget";

export const usageRows = () => Object.values(usageGroups);

export function UsagePage() {
  const period = signal<Period>("7");
  const summary = signal<UsageSummaryView | null>(null);
  const now = signal(Date.now());
  const unavailable = signal(false);
  const connection = computed(() => environmentOf(settingsTarget())?.connection);
  const prices = computed(() => JSON.stringify(settingsIn(settingsTarget()).usagePriceOverrides));
  const load = latest();
  const request = () => ({ envId: settingsTarget(), days: Number(period()), status: connection(), prices: prices() });
  watch(request, ({ envId, days, status }) => {
    const fresh = load();
    const at = Date.now();
    now.set(at);
    summary.set(null);
    unavailable.set(status === "offline");
    if (status !== "online") return;
    const since = trendSince(at, days);
    usageSummary(envId, since, trendStarts(since, at, days === 1), historyStarts(at))
      .then((view) => {
        if (!fresh()) return;
        summary.set(view);
        unavailable.set(view.error != null);
      })
      .catch(() => { if (fresh()) unavailable.set(true); });
  });
  return (
    <UsageDashboard
      envId={settingsTarget()}
      trailing={<EnvironmentTarget testID="usage-target" />}
      catalog={agentsIn(settingsTarget())}
      summary={summary()}
      now={now()}
      period={period()}
      unavailable={unavailable()}
      onPeriod={(next) => period.set(next)}
    />
  );
}
