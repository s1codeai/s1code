import { mount, signal } from "nsh";
import { Window } from "nsh/desktop";
import { UsageDashboard, type UsageTab } from "../src/features/usage/UsageDashboard";
import { historyStarts, trendSince, trendStarts } from "../src/features/usage/usage";
import type { EnvironmentView, UsageBucketView, UsageSummaryView } from "../src/store/types";

const now = new Date(2026, 5, 15, 12).getTime();
const since = trendSince(now, 7);
const buckets = trendStarts(since, now, false).map((start) => ({
  agentId: "claude", modelId: "claude-opus-5-5", hour: Math.floor(start / 3_600_000), start, turns: 12, pricedTurns: 12,
  inputTokens: 2_400_000, outputTokens: 60_000, cacheReadTokens: 1_900_000, cacheWriteTokens: 120_000, cacheSavingsUsd: 4,
  unratedCacheReads: 0, timedTurns: 4, streamMs: 60_000, streamTokens: 3_600, costUsd: 3.2,
}) as UsageBucketView);
const summary = {
  buckets,
  history: historyStarts(now).slice(-30).map((start) => ({ day: 0, start, tokens: 2_460_000, turns: 12, pricedTurns: 12, costUsd: 3.2 })),
  sessions: [{ agentId: "claude", count: 8 }],
} as UsageSummaryView;

function Fixture() {
  const tab = signal<UsageTab>("summary");
  const loaded = signal(false);
  const machines = [{ envId: "local", connection: "online" } as EnvironmentView];
  return (
    <UsageDashboard
      tab={tab()}
      onTab={(next) => tab.set(next)}
      machines={machines}
      reachable={machines}
      reading={{ machines: "", view: null, figures: loaded() ? { now, days: 7, summary } : null }}
      dimmed={false}
      limitsLoading={!loaded()}
      refreshing={false}
      onRefresh={() => loaded.set(!loaded())}
      now={now}
      period="7"
      onPeriod={() => undefined}
    />
  );
}

mount(() => <Window id="main"><Fixture /></Window>);
