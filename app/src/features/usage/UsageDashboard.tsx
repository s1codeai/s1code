import { computed, effect, signal, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { nextFrame } from "../../lib/timers";
import { environmentName } from "../../shared/names";
import { agentsIn } from "../../store/session";
import type { AgentView, EnvironmentView, UsageSummaryView, UsageView } from "../../store/types";
import { AgentLogo } from "../../ui/AgentLogo";
import { LevelBar } from "../../ui/ContextBar";
import { isNarrow } from "../../ui/layout";
import { Segmented } from "../../ui/Segmented";
import { Select } from "../../ui/Select";
import { SettingBlock, SettingGroup, SettingRow, SettingsHeader } from "../../ui/Setting";
import { Txt } from "../../ui/Txt";
import { StackedBar, UsageDot, UsageShare } from "../../ui/UsageCharts";
import { usageSettingsFocus } from "../../shared/dialogs";
import { settingText, Target } from "../settings/rows";
import { LimitMeters } from "./UsageCard";
import { usageStatusLabel } from "./UsageMachineFilter";
import { UsageCalendar, UsageMetricSwitch, UsageTrend } from "./UsagePlots";
import { UsagePrices } from "./UsagePrices";
import {
  cacheHitRate,
  chartSeries,
  compactNumber,
  formatCost,
  formatSpeed,
  percent,
  shareOf,
  summarize,
  totalTokens,
  usageRows,
  wholeNumber,
  type UsageBreakdown,
  type UsageMetric,
  type UsageTotals,
} from "./usage";

export const usageGroups = {
  tokens: settingText("usage.group.tokens", { aliases: ["usage.period.label"] }),
  trend: settingText("usage.trend"),
  breakdown: settingText("usage.group.breakdown"),
  speed: settingText("usage.modelSpeed"),
  calendar: settingText("usage.calendar"),
  prices: settingText("usage.group.prices", { aliases: ["usage.price.add"] }),
  limits: settingText("usage.group.limits"),
};

export type Period = "1" | "7" | "30" | "90";

const periodLabels: Record<Period, () => string> = {
  "1": () => t("usage.period.day"),
  "7": () => t("usage.period.week"),
  "30": () => t("usage.period.month"),
  "90": () => t("usage.period.quarter"),
};

const PERIODS: Period[] = ["1", "7", "30", "90"];

const cellWidths = {
  64: "w-[64px] shrink-0 items-end",
  84: "w-[84px] shrink-0 items-end",
  88: "w-[88px] shrink-0 items-end",
} as const;

function Cell(props: { width: keyof typeof cellWidths; children: JSX.Element }) {
  return <View class={cellWidths[props.width]}>{props.children}</View>;
}

function LimitsCard(props: { agent: AgentView; machine?: EnvironmentView; now: number }) {
  const plan = () => props.agent.limits?.plan;
  const id = () => props.machine ? `${props.machine.envId}-${props.agent.agentId}` : props.agent.agentId;
  return (
    <SettingBlock testID={`usage-limits-${id()}`}>
      <View class="gap-2.5">
        <View class="flex-row items-center gap-2">
          <AgentLogo kind={props.agent.kind} size={14} mono="3" />
          <View class="min-w-0 flex-1">
            <Txt lines={1} weight="medium">{props.agent.name}</Txt>
            <If when={props.machine}>
              {(env) => <Txt size="small" tone="3" lines={1}>{environmentName(env())}</Txt>}
            </If>
          </View>
          <If when={plan()}>
            {(name) => <Txt size="small" tone="3">{t("usage.planName", { plan: name().charAt(0).toUpperCase() + name().slice(1) })}</Txt>}
          </If>
        </View>
        <View class="gap-2.5">
          <LimitMeters limits={props.agent.limits} now={props.now} testID={`usage-limit-${id()}`} />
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

function UsageOverview(props: { total: UsageTotals; sessions: number }) {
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

function TokenCost(props: { usage: UsageTotals }) {
  return (
    <View class="shrink-0 flex-row items-baseline gap-3">
      <Cell width={64}>
        <Txt size="small" tone="2" tabular lines={1}>{compactNumber(totalTokens(props.usage))}</Txt>
      </Cell>
      <Cell width={88}>
        <Txt size="small" tabular lines={1}>{formatCost(props.usage.cost, props.usage.pricedTurns < props.usage.turns)}</Txt>
      </Cell>
    </View>
  );
}

export function UsageDashboard(props: {
  machines: EnvironmentView[];
  filter?: JSX.Element;
  view: UsageView | null;
  shown: { summary: UsageSummaryView; now: number; days: number } | null;
  now: number;
  period: Period;
  failed: boolean;
  onPeriod: (period: Period) => void;
}) {
  const agents = computed(() => props.machines.flatMap((env) => agentsIn(env.envId).map((agent) => ({ env, agent }))));
  const catalog = computed(() => agents().map((row) => row.agent));
  const limited = () => agents().filter(({ agent }) => agent.enabled && agent.kind !== "fake" && (agent.limits?.windows.length ?? 0) > 0);
  const summary = () => props.shown?.summary;
  const retained = () => Boolean(props.shown) && !props.view?.summary;
  const pending = () => !props.failed && (!props.view || props.view.machines.some((row) => row.status === "loading"));
  const issues = () => (props.view?.machines ?? []).filter((row) => row.status !== "ready");
  const statusTitle = () => {
    if (props.machines.length === 0) return t("usage.machine.select");
    return pending() ? t("usage.loading") : t("usage.unavailable");
  };
  const buckets = computed(() => {
    const ids = new Set(catalog().filter((agent) => agent.kind === "fake").map((agent) => agent.agentId));
    return (summary()?.buckets ?? []).filter((bucket) => !ids.has(bucket.agentId));
  });
  const totals = computed(() => summarize(buckets()));
  const total = () => totals().total;
  const trendMetric = signal<UsageMetric>("tokens");
  const calendarMetric = signal<UsageMetric>("tokens");
  const breakdown = signal<UsageBreakdown>("agent");
  const series = signal("");
  const sessions = computed(() => new Map((summary()?.sessions ?? []).map((row) => [row.agentId, row.count])));
  const sessionCount = () => [...sessions().values()].reduce((sum, count) => sum + count, 0);
  const modelSpeeds = computed(() => totals().agents.flatMap((agent) =>
    agent.models.filter((model) => model.speed !== null).map((model) => ({ ...model, agentId: agent.agentId })),
  ).sort((a, b) => (b.speed ?? 0) - (a.speed ?? 0)));
  const rows = computed(() => usageRows(totals(), catalog()));
  const agentName = (id: string) => catalog().find((agent) => agent.agentId === id)?.name ?? id;
  const allSeries = computed(() => chartSeries(buckets(), rows(), breakdown(), agentName));
  const allSeriesLabel = () => breakdown() === "model" ? t("usage.allModels") : t("usage.allAgents");
  const seriesOptions = computed(() => [
    { value: "", label: allSeriesLabel() },
    ...allSeries().map((item) => ({ value: item.id, label: item.label, leading: () => <UsageDot hue={item.hue} tint={item.tint} /> })),
  ]);
  const activeSeries = () => seriesOptions().some((option) => option.value === series()) ? series() : "";
  const shownSeries = () => activeSeries() ? allSeries().filter((item) => item.id === activeSeries()) : allSeries();
  const trendBuckets = computed(() => shownSeries().flatMap((item) => item.buckets));
  let limitAnchor: ViewRef | undefined;
  let tokenAnchor: ViewRef | undefined;
  effect(() => {
    const section = usageSettingsFocus();
    const ready = section === "limits" ? limited().length > 0 : Boolean(summary()) || !pending();
    if (!section || !ready) return;
    nextFrame(() => {
      const anchor = section === "limits" ? limitAnchor : tokenAnchor;
      anchor?.reveal({ animated: false });
    });
  });
  return (
    <View class="w-full" testID="usage-page">
      <SettingsHeader title={isNarrow() ? undefined : t("settings.page.usage")} description={t("usage.pageHint")} titleTrailing={props.filter} />
      <View ref={(ref) => { tokenAnchor = ref; }}>
        <Target entry={usageGroups.tokens}>
          <SettingGroup
            label={t("usage.group.tokens")}
            testID="usage-tokens"
            trailing={<Segmented
              testID="usage-period"
              label={t("usage.period.label")}
              value={props.period}
              options={PERIODS.map((value) => ({ value, label: periodLabels[value](), testID: `usage-period-${value}` }))}
              onChange={props.onPeriod}
            />}
          >
            <If
              when={summary()}
              else={<SettingRow title={statusTitle()} />}
            >
              <UsageOverview total={total()} sessions={sessionCount()} />
            </If>
            <If when={retained()}>
              <SettingBlock><Txt size="small" tone="3">{t("usage.machine.previousTotals")}</Txt></SettingBlock>
            </If>
            <If when={issues().length > 0}>
              <If when={props.view?.summary}><SettingBlock><Txt size="small" tone="warning">{t("usage.machine.partialTotals")}</Txt></SettingBlock></If>
              <Each of={issues()} key={(row) => row.envId}>
                {(row) => (
                  <SettingRow
                    dense
                    title={environmentName(props.machines.find((env) => env.envId === row().envId))}
                    description={usageStatusLabel[row().status]()}
                  />
                )}
              </Each>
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
                      breakdown.set(value);
                      series.set("");
                    }}
                  />
                  <Select testID="usage-trend-series" value={activeSeries()} label={t("usage.series")} options={seriesOptions()} onChange={(value) => series.set(value)} />
                </View>
                <UsageTrend series={shownSeries()} buckets={trendBuckets()} now={props.shown?.now ?? props.now} days={props.shown?.days ?? Number(props.period)} metric={trendMetric()} label={seriesOptions().find((option) => option.value === activeSeries())?.label ?? allSeriesLabel()} />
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
                <Cell width={64}><Txt size="small" tone="3" lines={1}>{t("usage.tokensLabel")}</Txt></Cell>
                <Cell width={88}><Txt size="small" tone="3" lines={1}>{t("usage.costShort")}</Txt></Cell>
              </View>
            </SettingBlock>
            <Each of={rows()} key={(row) => row.usage.agentId}>
              {(row) => (
                <SettingBlock testID={`usage-agent-${row().usage.agentId}`}>
                  <View class="gap-2.5">
                    <View class="flex-row items-center gap-3">
                      <View class="min-w-0 flex-1 flex-row items-center gap-2">
                        <UsageDot hue={row().hue} />
                        <Txt grow lines={1} weight="medium">{row().info?.name ?? row().usage.agentId}</Txt>
                      </View>
                      <TokenCost usage={row().usage} />
                    </View>
                    <View class="gap-1.5 pl-4">
                      <Txt size="small" tone="3" tabular>{t("usage.agentDetails", {
                        sessions: sessionLabel(sessions().get(row().usage.agentId) ?? 0),
                        share: percent(row().share),
                      })}</Txt>
                      <UsageShare hue={row().hue} share={row().share} />
                    </View>
                    <Each of={row().usage.models.filter((model) => model.turns > 0)} key={(model) => model.modelId ?? ""}>
                      {(model, index) => (
                        <View class="gap-1.5 pl-4">
                          <View class="flex-row items-baseline gap-3">
                            <Txt size="small" tone="2" grow lines={1}>{model().modelId ?? t("usage.unknownModel")}</Txt>
                            <TokenCost usage={model()} />
                          </View>
                          <UsageShare model hue={row().hue} tint={index()} share={shareOf(totalTokens(model()), totalTokens(row().usage))} />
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
                <Cell width={84}><Txt size="small" tone="3" lines={1}>{t("usage.speed")}</Txt></Cell>
                <Cell width={88}><Txt size="small" tone="3" lines={1}>{t("usage.timedColumn")}</Txt></Cell>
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
                    <Cell width={84}><Txt size="small" tabular lines={1}>{formatSpeed(row().speed)}</Txt></Cell>
                    <Cell width={88}><Txt size="small" tone="2" tabular lines={1}>{wholeNumber(row().timedTurns)}</Txt></Cell>
                  </View>
                </SettingBlock>
              )}
            </Each>
          </SettingGroup>
        </Target>
      </If>
      <If when={summary()}>
        <Target entry={usageGroups.calendar}>
          <SettingGroup
            label={t("usage.calendar")}
            trailing={<UsageMetricSwitch id="usage-calendar-metric" value={calendarMetric()} onChange={(value) => calendarMetric.set(value)} />}
            testID="usage-calendar"
          >
            <SettingBlock>
              <View class="gap-2">
                <Txt size="small" tone="3">{t("usage.calendarScope")}</Txt>
                <UsageCalendar history={summary()?.history ?? []} now={props.shown?.now ?? props.now} metric={calendarMetric()} />
              </View>
            </SettingBlock>
          </SettingGroup>
        </Target>
      </If>
      <Target entry={usageGroups.prices}><UsagePrices machines={props.machines} /></Target>
      <If when={limited().length > 0}>
        <View ref={(ref) => { limitAnchor = ref; }}>
          <Target entry={usageGroups.limits}>
            <SettingGroup label={t("usage.group.limits")} testID="usage-limits">
              <Each of={limited()} key={({ env, agent }) => JSON.stringify([env.envId, agent.agentId])}>
                {(row) => <LimitsCard agent={row().agent} machine={props.machines.length > 1 ? row().env : undefined} now={props.now} />}
              </Each>
            </SettingGroup>
          </Target>
        </View>
      </If>
    </View>
  );
}
