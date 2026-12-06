import { cleanup, computed, effect, signal, untracked, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { agents, localEnvironment, settings } from "../../../store/session";
import type { AgentView, UsageSummaryView } from "../../../store/types";
import { usageSummary } from "../../../store/workbench";
import { LevelBar } from "../../../ui/ContextBar";
import { AgentLogo } from "../../../ui/AgentLogo";
import { Segmented } from "../../../ui/Segmented";
import { SettingBlock, SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { isNarrow } from "../../../ui/layout";
import { Select } from "../../../ui/Select";
import { StackedBar, UsageDot, UsageShare, type UsageHue } from "../../../ui/UsageCharts";
import { Txt } from "../../../ui/Txt";
import { usageSettingsFocus } from "../../../shared/dialogs";
import { settingText, Target } from "../rows";
import { LimitMeters } from "../../usage/UsageCard";
import { UsagePrices } from "../../usage/UsagePrices";
import { UsageCalendar, UsageTrend, UsageMetricSwitch, type UsageSeries } from "../../usage/UsagePlots";
import { cacheHitRate, compactNumber, formatCost, formatSpeed, historyStarts, percent, shareOf, summarize, totalTokens, trendSince, trendStarts, wholeNumber, type UsageMetric, type UsageTotals } from "../../usage/usage";

const usageGroups = {
  tokens: settingText("usage.group.tokens", { aliases: ["usage.period.label"] }),
  trend: settingText("usage.trend"),
  breakdown: settingText("usage.group.breakdown"),
  speed: settingText("usage.modelSpeed"),
  calendar: settingText("usage.calendar"),
  prices: settingText("usage.group.prices", { aliases: ["usage.price.add"] }),
  limits: settingText("usage.group.limits"),
};

export const usageRows = () => Object.values(usageGroups);

const PERIODS = ["1", "7", "30", "90"] as const;
type Period = (typeof PERIODS)[number];

function periodLabel(period: Period): string {
  switch (period) {
    case "1": return t("usage.period.day");
    case "7": return t("usage.period.week");
    case "30": return t("usage.period.month");
    default: return t("usage.period.quarter");
  }
}

function LimitsCard(props: { agent: AgentView; now: number }) {
  const plan = () => props.agent.limits?.plan;
  return (
    <SettingBlock testID={`usage-limits-${props.agent.agentId}`}>
      <View class="gap-2.5">
        <View class="flex-row items-center gap-2">
          <AgentLogo kind={props.agent.kind} size={14} mono="3" />
          <Txt grow lines={1} weight="medium">{props.agent.name}</Txt>
          <If when={plan()}>
            {(name) => <Txt size="small" tone="3">{t("usage.planName", { plan: name().charAt(0).toUpperCase() + name().slice(1) })}</Txt>}
          </If>
        </View>
        <View class="gap-2.5">
          <LimitMeters limits={props.agent.limits} now={props.now} testID={`usage-limit-${props.agent.agentId}`} />
        </View>
      </View>
    </SettingBlock>
  );
}

function Metric(props: { label: string; value: string; detail: string; testID?: string; children?: JSX.Element }) {
  return (
    <View class="min-w-[140px] flex-1 gap-0.5">
      <Txt size="small" tone="3">{props.label}</Txt>
      <Txt size="heading" weight="semibold" tabular testID={props.testID}>{props.value}</Txt>
      <Txt size="small" tone="3" tabular>{props.detail}</Txt>
      {props.children}
    </View>
  );
}

function Overview(props: { total: UsageTotals; sessions: number }) {
  const total = () => props.total;
  const hit = () => cacheHitRate(total());
  const unpriced = () => total().turns - total().pricedTurns;
  const hasPartial = () => unpriced() > 0 || total().unratedCacheReads > 0;
  const parts = () => [
    { label: t("usage.uncachedInput"), value: Math.max(0, total().input - total().cacheRead - total().cacheWrite) },
    { label: t("usage.price.read"), value: total().cacheRead },
    { label: t("usage.price.write"), value: total().cacheWrite },
    { label: t("usage.price.output"), value: total().output },
  ].map((part) => ({ ...part, detail: compactNumber(part.value) }));
  return (
    <SettingBlock testID="usage-total">
      <View class="gap-4 py-1">
        <View class="gap-1">
          <Txt size="small" tone="3">{t("usage.processedTokens")}</Txt>
          <Txt size="display" weight="semibold" tabular testID="usage-total-tokens">{compactNumber(totalTokens(total()))}</Txt>
          <Txt size="small" tone="3" tabular>{sessionLabel(props.sessions)}</Txt>
        </View>
        <If when={total().turns > 0} else={<Txt size="small" tone="3" testID="usage-empty">{t("usage.empty")}</Txt>}>
          <StackedBar label={t("usage.tokenTypes")} segments={parts()} />
        </If>
        <View class="gap-3.5 border-t border-line-1 pt-3.5">
          <View class="flex-row flex-wrap gap-x-6 gap-y-3.5">
            <Metric label={t("usage.costLabel")} value={formatCost(total().cost, unpriced() > 0)} testID="usage-total-cost"
              detail={unpricedLabel(unpriced())} />
            <Metric label={t("usage.cacheHit")} value={hit() === null ? "—" : percent(hit() ?? 0)} detail={t("usage.cacheHitBasis")}>
              <If when={hit() !== null}><View class="w-full pt-1.5"><LevelBar share={hit() ?? 0} /></View></If>
            </Metric>
          </View>
          <View class="flex-row flex-wrap gap-x-6 gap-y-3.5">
            <Metric label={t("usage.cacheSavings")} value={formatCost(total().turns > 0 && total().cacheRead === 0 ? 0 : total().savings, total().unratedCacheReads > 0)}
              detail={t("usage.cacheSavingsBasis")} />
            <Metric label={t("usage.averageSpeed")} value={formatSpeed(total().speed)}
              detail={timedLabel(total().timedTurns)} />
          </View>
        </View>
        <If when={total().cost !== null || hasPartial()}>
          <Txt size="small" tone="3">{hasPartial() ? t("usage.costPartialHint") : t("usage.costHint")}</Txt>
        </If>
      </View>
    </SettingBlock>
  );
}

function unpricedLabel(count: number): string {
  if (count === 0) return t("usage.costBasis");
  return count === 1 ? t("usage.unpriced.one") : t("usage.unpriced.other", { count: wholeNumber(count) });
}

function sessionLabel(count: number): string {
  return count === 1 ? t("usage.session.one") : t("usage.session.other", { count: wholeNumber(count) });
}

function timedLabel(count: number): string {
  if (count === 0) return t("usage.timedReplyEmpty");
  return count === 1 ? t("usage.timedReply.one") : t("usage.timedReply.other", { count: wholeNumber(count) });
}

function TokenCost(props: { usage: UsageTotals }) {
  return (
    <View class="shrink-0 flex-row items-baseline gap-3">
      <View class="w-[64px] shrink-0 items-end">
        <Txt size="small" tone="2" tabular lines={1}>{compactNumber(totalTokens(props.usage))}</Txt>
      </View>
      <View class="w-[88px] shrink-0 items-end">
        <Txt size="small" tabular lines={1}>{formatCost(props.usage.cost, props.usage.pricedTurns < props.usage.turns)}</Txt>
      </View>
    </View>
  );
}

export function UsageDashboard(props: {
  catalog: AgentView[];
  summary: UsageSummaryView | null;
  now: number;
  period: Period;
  unavailable: boolean;
  onPeriod: (period: Period) => void;
}) {
  const limited = () => props.catalog.filter((agent) => agent.enabled && agent.kind !== "fake" && (agent.limits?.windows.length ?? 0) > 0);
  const buckets = computed(() => {
    const ids = new Set(props.catalog.filter((agent) => agent.kind === "fake").map((agent) => agent.agentId));
    return (props.summary?.buckets ?? []).filter((bucket) => !ids.has(bucket.agentId));
  });
  const totals = computed(() => summarize(buckets()));
  const total = () => totals().total;
  const trendMetric = signal<UsageMetric>("tokens");
  const calendarMetric = signal<UsageMetric>("tokens");
  const breakdown = signal<"agent" | "model">("agent");
  const series = signal("");
  const sessions = computed(() => new Map((props.summary?.sessions ?? []).map((row) => [row.agentId, row.count])));
  const sessionCount = () => [...sessions().values()].reduce((sum, count) => sum + count, 0);
  const modelSpeeds = computed(() => totals().agents.flatMap((agent) =>
    agent.models.filter((model) => model.speed !== null).map((model) => ({ ...model, agentId: agent.agentId })),
  ).sort((a, b) => (b.speed ?? 0) - (a.speed ?? 0)));
  const rows = computed(() => totals().agents.filter((row) => row.turns > 0).map((usage) => ({
    usage,
    info: props.catalog.find((agent) => agent.agentId === usage.agentId),
  })));
  const agentName = (id: string) => props.catalog.find((agent) => agent.agentId === id)?.name ?? id;
  const hueOf = (id: string, kind?: string): UsageHue => {
    const key = kind ?? id;
    return key === "claude" || key === "codex" || key === "agy" ? key : "other";
  };
  const chartSeries = computed(() => {
    const groups = new Map<string, UsageSeries>();
    for (const bucket of buckets()) {
      const row = rows().find(({ usage }) => usage.agentId === bucket.agentId);
      if (!row) continue;
      const models = row.usage.models.filter((model) => model.turns > 0);
      const modelId = bucket.modelId ?? null;
      const modelIndex = models.findIndex((model) => model.modelId === modelId);
      if (breakdown() === "model" && modelIndex < 0) continue;
      const id = breakdown() === "agent" ? bucket.agentId : JSON.stringify([bucket.agentId, modelId]);
      const group = groups.get(id);
      if (group) {
        group.buckets.push(bucket);
      } else {
        groups.set(id, {
          id,
          label: breakdown() === "agent" ? agentName(bucket.agentId) : modelId ?? t("usage.unknownModel"),
          hue: hueOf(bucket.agentId, row.info?.kind),
          tint: breakdown() === "model" ? modelIndex : undefined,
          buckets: [bucket],
        });
      }
    }
    return [...groups.values()];
  });
  const allSeriesLabel = () => breakdown() === "model" ? t("usage.allModels") : t("usage.allAgents");
  const seriesOptions = computed(() => [
    { value: "", label: allSeriesLabel() },
    ...chartSeries().map((series) => ({ value: series.id, label: series.label, leading: () => <UsageDot hue={series.hue} tint={series.tint} /> })),
  ]);
  const activeSeries = () => seriesOptions().some((option) => option.value === series()) ? series() : "";
  const shownSeries = () => activeSeries() ? chartSeries().filter((item) => item.id === activeSeries()) : chartSeries();
  const trendBuckets = computed(() => shownSeries().flatMap((item) => item.buckets));
  let limitAnchor: ViewRef | undefined;
  let tokenAnchor: ViewRef | undefined;
  effect(() => {
    const section = usageSettingsFocus();
    const ready = section === "limits" ? limited().length > 0 : props.summary !== null || props.unavailable;
    if (!section || !ready) return;
    const frame = requestAnimationFrame(() => {
      const anchor = section === "limits" ? limitAnchor : tokenAnchor;
      anchor?.reveal({ animated: false });
    });
    cleanup(() => cancelAnimationFrame(frame));
  });
  return (
    <View class="w-full" testID="usage-page">
      <SettingsHeader title={isNarrow() ? undefined : t("settings.page.usage")} description={t("usage.pageHint")} />
      <View ref={(ref) => { tokenAnchor = ref; }}>
        <Target entry={usageGroups.tokens}>
<SettingGroup
          label={t("usage.group.tokens")}
          testID="usage-tokens"
          trailing={<Segmented
            testID="usage-period"
            label={t("usage.period.label")}
            value={props.period}
            options={PERIODS.map((value) => ({ value, label: periodLabel(value), testID: `usage-period-${value}` }))}
            onChange={(value) => props.onPeriod(value as Period)}
          />}
        >
          <If
            when={props.summary && !props.summary.error}
            else={<SettingRow title={props.unavailable ? t("usage.unavailable") : t("usage.loading")} description={props.unavailable ? t("usage.unavailableHint") : undefined} />}
          >
            <Overview total={total()} sessions={sessionCount()} />
          </If>
        </SettingGroup>
</Target>
      </View>
      <If when={rows().length > 0}>
        <Target entry={usageGroups.trend}>
<SettingGroup
          label={t("usage.trend")}
          trailing={<UsageMetricSwitch id="usage-trend-metric" value={trendMetric()} onChange={(value) => trendMetric.set(value)} />}
          testID="usage-trend"
        >
          <SettingBlock>
            <View class="gap-3">
              <View class="flex-row flex-wrap items-center gap-2">
                <Segmented
                  testID="usage-trend-breakdown"
                  label={t("usage.breakdownLabel")}
                  value={breakdown()}
                  options={[
                    { value: "agent", label: t("usage.agentsLabel"), testID: "usage-trend-breakdown-agent" },
                    { value: "model", label: t("usage.modelLabel"), testID: "usage-trend-breakdown-model" },
                  ]}
                  onChange={(value) => {
                    breakdown.set(value === "model" ? "model" : "agent");
                    series.set("");
                  }}
                />
                <Select testID="usage-trend-series" value={activeSeries()} label={t("usage.series")} options={seriesOptions()} onChange={(value) => series.set(value)} />
              </View>
              <UsageTrend series={shownSeries()} buckets={trendBuckets()} now={props.now} days={Number(props.period)} metric={trendMetric()} label={seriesOptions().find((option) => option.value === activeSeries())?.label ?? allSeriesLabel()} />
            </View>
          </SettingBlock>
        </SettingGroup>
</Target>
      </If>
      <If when={rows().length > 0}>
        <Target entry={usageGroups.breakdown}>
<SettingGroup label={t("usage.group.breakdown")} testID="usage-breakdown">
          <SettingBlock>
            <View class="flex-row items-center gap-3">
              <Txt size="small" tone="3" grow lines={1}>{t("usage.agentsLabel")}</Txt>
              <View class="w-[64px] shrink-0 items-end"><Txt size="small" tone="3" lines={1}>{t("usage.tokensLabel")}</Txt></View>
              <View class="w-[88px] shrink-0 items-end"><Txt size="small" tone="3" lines={1}>{t("usage.costShort")}</Txt></View>
            </View>
          </SettingBlock>
          <Each of={rows()} key={(row) => row.usage.agentId}>
            {(row) => (
              <SettingBlock testID={`usage-agent-${row().usage.agentId}`}>
                <View class="gap-2.5">
                  <View class="flex-row items-center gap-3">
                    <View class="min-w-0 flex-1 flex-row items-center gap-2">
                      <UsageDot hue={hueOf(row().usage.agentId, row().info?.kind)} />
                      <Txt grow lines={1} weight="medium">{row().info?.name ?? row().usage.agentId}</Txt>
                    </View>
                    <TokenCost usage={row().usage} />
                  </View>
                  <View class="gap-1.5 pl-4">
                    <Txt size="small" tone="3" tabular>{t("usage.agentDetails", {
                      sessions: sessionLabel(sessions().get(row().usage.agentId) ?? 0),
                      share: percent(shareOf(totalTokens(row().usage), totalTokens(total()))),
                    })}</Txt>
                    <UsageShare hue={hueOf(row().usage.agentId, row().info?.kind)} share={shareOf(totalTokens(row().usage), totalTokens(total()))} />
                  </View>
                  <Each of={row().usage.models.filter((model) => model.turns > 0)} key={(model) => model.modelId ?? ""}>
                    {(model, index) => (
                      <View class="gap-1.5 pl-4">
                        <View class="flex-row items-baseline gap-3">
                          <Txt size="small" tone="2" grow lines={1}>{model().modelId ?? t("usage.unknownModel")}</Txt>
                          <TokenCost usage={model()} />
                        </View>
                        <UsageShare model hue={hueOf(row().usage.agentId, row().info?.kind)} tint={index()} share={shareOf(totalTokens(model()), totalTokens(row().usage))} />
                      </View>
                    )}
                  </Each>
                </View>
              </SettingBlock>
            )}
          </Each>
        </SettingGroup>
</Target>
      </If>
      <If when={modelSpeeds().length > 0}>
        <Target entry={usageGroups.speed}>
<SettingGroup label={t("usage.modelSpeed")} testID="usage-model-speed">
          <SettingBlock>
            <View class="flex-row items-baseline gap-3">
              <Txt size="small" tone="3" grow lines={1}>{t("usage.modelLabel")}</Txt>
              <View class="w-[84px] shrink-0 items-end"><Txt size="small" tone="3" lines={1}>{t("usage.speed")}</Txt></View>
              <View class="w-[88px] shrink-0 items-end"><Txt size="small" tone="3" lines={1}>{t("usage.timedColumn")}</Txt></View>
            </View>
          </SettingBlock>
          <Each of={modelSpeeds()} key={(row) => JSON.stringify([row.agentId, row.modelId])}>
            {(row) => (
              <SettingBlock>
                <View class="flex-row items-baseline gap-3">
                  <View class="min-w-0 flex-1">
                    <Txt size="small" lines={1}>{row().modelId ?? t("usage.unknownModel")}</Txt>
                    <Txt size="kbd" tone="3" lines={1}>{agentName(row().agentId)}</Txt>
                  </View>
                  <View class="w-[84px] shrink-0 items-end"><Txt size="small" tabular lines={1}>{formatSpeed(row().speed)}</Txt></View>
                  <View class="w-[88px] shrink-0 items-end"><Txt size="small" tone="2" tabular lines={1}>{wholeNumber(row().timedTurns)}</Txt></View>
                </View>
              </SettingBlock>
            )}
          </Each>
        </SettingGroup>
</Target>
      </If>
      <If when={props.summary && !props.summary.error && props.summary.history != null}>
        <Target entry={usageGroups.calendar}>
<SettingGroup
          label={t("usage.calendar")}
          trailing={<UsageMetricSwitch id="usage-calendar-metric" value={calendarMetric()} onChange={(value) => calendarMetric.set(value)} />}
          testID="usage-calendar"
        >
          <SettingBlock>
            <View class="gap-2">
              <Txt size="small" tone="3">{t("usage.calendarScope")}</Txt>
              <UsageCalendar history={props.summary?.history ?? []} now={props.now} metric={calendarMetric()} />
            </View>
          </SettingBlock>
        </SettingGroup>
</Target>
      </If>
      <Target entry={usageGroups.prices}><UsagePrices /></Target>
      <If when={limited().length > 0}>
        <View ref={(ref) => { limitAnchor = ref; }}>
          <Target entry={usageGroups.limits}>
<SettingGroup label={t("usage.group.limits")} testID="usage-limits">
            <Each of={limited()} key={(agent) => agent.agentId}>
              {(agent) => <LimitsCard agent={agent()} now={props.now} />}
            </Each>
          </SettingGroup>
</Target>
        </View>
      </If>
    </View>
  );
}

export function UsagePage() {
  const period = signal<Period>("7");
  const summary = signal<UsageSummaryView | null>(null);
  const now = signal(Date.now());
  const unavailable = signal(false);
  const connection = computed(() => localEnvironment()?.connection);
  const prices = computed(() => JSON.stringify(settings().usagePriceOverrides));
  effect(() => {
    const days = Number(period());
    const status = connection();
    prices();
    let active = true;
    cleanup(() => { active = false; });
    untracked(() => {
      const at = Date.now();
      now.set(at);
      summary.set(null);
      unavailable.set(status === "offline");
      if (status !== "online") return;
      const since = trendSince(at, days);
      usageSummary(since, trendStarts(since, at, days === 1), historyStarts(at))
        .then((view) => {
          if (!active) return;
          summary.set(view);
          unavailable.set(view.error != null);
        })
        .catch(() => { if (active) unavailable.set(true); });
    });
  });
  return <UsageDashboard catalog={agents()} summary={summary()} now={now()} period={period()} unavailable={unavailable()} onPeriod={(next) => period.set(next)} />;
}
