import { computed, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Chevron, disclosure, Reveal, Spinner, Swap } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { tn } from "../../i18n/format";
import { checkedLabel, providerPlan } from "../settings/providers/status";
import { environmentName } from "../../shared/names";
import { agentsIn } from "../../store/session";
import type { AgentView, EnvironmentView, UsageSummaryView, UsageView } from "../../store/types";
import { AgentLogo } from "../../ui/AgentLogo";
import { Tip } from "../../ui/Tip";
import { isNarrow, isWide } from "../../ui/layout";
import { Segmented } from "../../ui/Segmented";
import { Select } from "../../ui/Select";
import { SettingBlock, SettingCard, SettingGroup, SettingRow, SettingsHeader } from "../../ui/Setting";
import { Txt } from "../../ui/Txt";
import { StackedBar, UsageDot, UsageShare } from "../../ui/UsageCharts";
import { settingText, Target } from "../settings/rows";
import { LimitMeters } from "./UsageCard";
import { usageStatusLabel } from "./UsageMachineFilter";
import { UsageCalendar, UsageTrend } from "./UsagePlots";
import { UsageSummary } from "./UsageSummary";
import { UsagePrices } from "./UsagePrices";
import {
  cacheHitRate,
  chartSeries,
  compactNumber,
  formatCost,
  formatSpeed,
  historyDays,
  percent,
  shareOf,
  summarize,
  totalTokens,
  usageRows,
  wholeNumber,
  type UsageBreakdown,
  type UsageMetric,
  type UsageTotals,
  type UsageRow,
} from "./usage";

export const usageGroups = {
  summary: settingText("usage.group.tokens", { aliases: ["usage.tab.summary"] }),
  tokens: settingText("usage.tokensLabel", { aliases: ["usage.period.label"] }),
  trend: settingText("usage.trend"),
  breakdown: settingText("usage.group.breakdown"),
  speed: settingText("usage.modelSpeed"),
  calendar: settingText("usage.calendar"),
  prices: settingText("usage.group.prices", { aliases: ["usage.price.add"] }),
  limits: settingText("usage.group.limits"),
};

export type UsageTab = UsageMetric | "limits" | "summary";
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

export function LimitsCard(props: { compact?: boolean; agent: AgentView; machine?: EnvironmentView; now: number }) {
  const plan = () => providerPlan(props.agent, props.compact);
  const updated = () => props.agent.limits?.updatedAt;
  const count = () => props.agent.limits?.windows.length ?? 0;
  const status = () => {
    const agent = props.agent;
    if (agent.probePending) return t("usage.loading");
    if (agent.health?.authStatus === "unauthenticated") return t("settings.provider.unauthenticated");
    if (agent.kind === "opencode" && agent.limits) {
      return agent.health?.authType === "opencodeConsole" ? t("usage.limits.noBudget") : t("usage.limits.noWorkspace");
    }
    if (["apiKey", "bedrock", "amazonBedrock", "gcp", "vertex", "foundry", "customEndpoint", "gemini-api-key", "agent-platform"].includes(agent.health?.authType ?? "")) return t("usage.limits.unsupported");
    return t("usage.limits.unavailable");
  };
  const id = () => props.machine ? `${props.machine.envId}-${props.agent.agentId}` : props.agent.agentId;
  const identity = () => (
    <View class="min-w-0 gap-0.5" classList={{ "items-center": props.compact }}>
      <View class="flex-row items-center gap-2">
        <AgentLogo kind={props.agent.kind} size={16} />
        <Txt size="title" weight="semibold" shrink lines={1}>{props.agent.name}</Txt>
        <If when={!props.compact && isWide() && plan()}>
          {(name) => <Txt size="small" tone="3" shrink lines={1}>{name()}</Txt>}
        </If>
      </View>
      <If when={(props.compact || !isWide()) && plan()}>
        {(name) => <Txt size="small" tone="3" lines={1}>{name()}</Txt>}
      </If>
      <If when={props.machine}>
        {(env) => <Txt size="small" tone="3" lines={1}>{environmentName(env())}</Txt>}
      </If>
    </View>
  );
  const body = () => (
    <View class="gap-1.5">
      <If when={count() > 0} else={<Txt size="small" tone="3">{status()}</Txt>}>
        <If when={(props.agent.checkedAt ?? 0) - (updated() ?? 0) > 30_000}>
          <Txt size="small" tone="warning">{t("usage.limits.cached")}</Txt>
        </If>
        <LimitMeters compact={props.compact} agent={props.agent} now={props.now} testID={`usage-limit-${id()}`} />
      </If>
    </View>
  );
  return (
    <If when={props.compact} else={
      <SettingCard raised testID={`usage-limits-${id()}`}>
        <SettingBlock>
          <View class="gap-3 px-1 py-1">
            <View class="flex-row items-center justify-between gap-2">
              <View class="min-w-0 flex-1">{identity()}</View>
              <If when={updated()}>{(at) => <Txt size="kbd" tone="3" tabular>{checkedLabel(at(), props.now)}</Txt>}</If>
            </View>
            {body()}
          </View>
        </SettingBlock>
      </SettingCard>
    }>
      <View testID={`usage-summary-limits-${id()}`} class="gap-3 border-l border-t border-line-1 px-2 py-3.5"
        style={{ flexGrow: Math.max(1, count()), flexBasis: count() ? Math.max(142, Math.min(4, count()) * 60 + 18) : 232 }}>
        {identity()}
        {body()}
      </View>
    </If>
  );
}

function Metric(props: { label: string; value: string; detail?: string; testID?: string; primary?: boolean }) {
  return (
    <View class="min-w-0 gap-1" classList={{ "flex-1": !props.primary || isWide(), "w-full": props.primary && !isWide() }}
      tooltip={props.detail ? <Tip label={props.label} detail={props.detail} /> : undefined}>
      <View class="min-w-0 flex-row items-center gap-1">
        <Txt size="small" tone="3" shrink>{props.label}</Txt>
        <If when={props.detail}><Icon name="info" size={14} tone="4" /></If>
      </View>
      <Txt size={props.primary && !isWide() ? "display" : "hero"} weight="semibold" tabular testID={props.testID}>{props.value}</Txt>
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

function UsageOverview(props: { total: UsageTotals; sessions: number; metric: UsageMetric }) {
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
      <View class="gap-3.5 px-1 py-1">
        <View class="flex-row flex-wrap items-center gap-y-3" classList={{ "gap-x-4": isWide(), "gap-x-2": !isWide() }}>
          <If when={props.metric === "cost"} else={
            <Metric primary label={t("usage.processedTokens")} testID="usage-total-tokens" value={compactNumber(totalTokens(total()))} />
          }>
            <Metric primary label={t("usage.costLabel")} testID="usage-total-cost"
              value={formatCost(total().cost, unpriced() > 0)} detail={t("usage.costBasis")} />
          </If>
          <If when={isWide()}><View class="h-10 w-px bg-line-1" /></If>
          <If when={props.metric === "tokens"} else={
            <Metric label={t("usage.cacheSavings")} value={formatCost(total().turns > 0 && total().cacheRead === 0 ? 0 : total().savings, total().unratedCacheReads > 0)}
              detail={t("usage.cacheSavingsBasis")} />
          }>
            <Metric label={t("usage.cacheHit")} value={hit() === null ? "—" : percent(hit() ?? 0)} detail={t("usage.cacheHitBasis")} />
          </If>
          <View class="h-10 w-px bg-line-1" />
          <Metric label={t("usage.sessions")} value={wholeNumber(props.sessions)} />
          <If when={props.metric === "tokens" && total().speed !== null}>
            <View class="h-10 w-px bg-line-1" />
            <Metric label={t("usage.averageSpeed")} value={formatSpeed(total().speed)} detail={timedLabel(total().timedTurns)} />
          </If>
        </View>
        <If when={total().turns > 0} else={<Txt size="small" tone="3" testID="usage-empty">{t("usage.empty")}</Txt>}>
          <If when={props.metric === "tokens"} else={
            <Txt size="small" tone="3">{[unpricedLabel(unpriced()), hasPartial() ? t("usage.costPartialHint") : t("usage.costHint")].join(" · ")}</Txt>
          }>
            <StackedBar label={t("usage.tokenTypes")} segments={parts()} />
          </If>
        </If>
      </View>
    </SettingBlock>
  );
}

function TokenCost(props: { usage: UsageTotals; metric: UsageMetric }) {
  return (
    <View class="shrink-0 flex-row items-baseline gap-3">
      <Cell width={64}>
        <Txt size="small" tone={props.metric === "tokens" ? "1" : "3"} weight={props.metric === "tokens" ? "semibold" : "normal"} tabular lines={1}>{compactNumber(totalTokens(props.usage))}</Txt>
      </Cell>
      <Cell width={88}>
        <Txt size="small" tone={props.metric === "cost" ? "1" : "3"} weight={props.metric === "cost" ? "semibold" : "normal"} tabular lines={1}>{formatCost(props.usage.cost, props.usage.pricedTurns < props.usage.turns)}</Txt>
      </Cell>
    </View>
  );
}

function AgentBreakdown(props: { row: UsageRow; metric: UsageMetric; detail: string; amount: (usage: UsageTotals) => number }) {
  const state = disclosure();
  const usage = () => props.row.usage;
  const models = () => usage().models;
  const name = () => props.row.info?.name ?? usage().agentId;
  const count = () => tn("picker.modelCount", models().length);
  return (
    <SettingBlock testID={`usage-agent-${usage().agentId}`}>
      <Pressable shape="row" label={[name(), count()].join(" · ")} expanded={state.open()} onPress={state.toggle}
        testID={`usage-expand-${usage().agentId}`}>
        <View class="flex-row items-center gap-3">
          <View class="min-w-0 flex-1 gap-0.5">
            <View class="min-w-0 flex-row items-center gap-2">
              <AgentLogo kind={props.row.info?.kind ?? usage().agentId} size={16} />
              <Txt shrink lines={1} weight="medium">{name()}</Txt>
              <If when={isWide()}><Txt size="small" tone="3">{count()}</Txt></If>
              <Chevron open={state.open()} small />
            </View>
            <If when={isWide()}>
              <View class="pl-6"><Txt size="small" tone="3" tabular>{props.detail}</Txt></View>
            </If>
          </View>
          <If when={isWide()}>
            <View class="w-1/4 pr-2"><UsageShare hue={props.row.hue} share={props.row.share} /></View>
          </If>
          <TokenCost metric={props.metric} usage={usage()} />
        </View>
        <If when={!isWide()}>
          <View class="gap-1.5 pl-6 pt-1">
            <Txt size="small" tone="3" tabular>{props.detail}</Txt>
            <UsageShare hue={props.row.hue} share={props.row.share} />
          </View>
        </If>
      </Pressable>
      <Reveal open={state.open()} animate={state.animate()} content={
        <View class="gap-2.5 pl-6 pt-3" testID={`usage-models-${usage().agentId}`}>
          <Each of={models()} key={(model) => model.modelId ?? ""}>
            {(model, index) => (
              <View class="gap-1.5">
                <View class="flex-row items-baseline gap-3">
                  <Txt size="small" tone="2" grow lines={1}>{model().modelId ?? t("usage.unknownModel")}</Txt>
                  <TokenCost metric={props.metric} usage={model()} />
                </View>
                <UsageShare model hue={props.row.hue} tint={index()} share={shareOf(props.amount(model()), props.amount(usage()))} />
              </View>
            )}
          </Each>
        </View>
      } />
    </SettingBlock>
  );
}

export function UsageDashboard(props: {
  tab: UsageTab;
  onTab: (tab: UsageTab) => void;
  checking: boolean;
  onRefresh: () => void;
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
  const limited = () => agents().filter(({ env, agent }) => env.connection === "online" && agent.enabled && agent.kind !== "fake"
    && (agent.limits?.windows.length || (props.tab === "limits" && agent.health?.installed
      && ["claude", "codex", "agy", "opencode"].includes(agent.kind))));
  const offline = () => props.machines.filter((env) => env.connection !== "online");
  const limitsStatus = () => {
    if (!props.machines.length) return t("usage.machine.select");
    return props.checking ? t("usage.loading") : t("usage.limits.empty");
  };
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
  const metric = (): UsageMetric => props.tab === "cost" ? "cost" : "tokens";
  const days = computed(() => historyDays(summary()?.history ?? [], props.shown?.now ?? props.now));
  const refreshing = () => props.tab === "limits" ? props.checking
    : (props.machines.length > 0 && pending()) || (props.tab === "summary" && props.checking);
  const breakdown = signal<UsageBreakdown>("agent");
  const series = signal("");
  const sessions = computed(() => new Map((summary()?.sessions ?? []).map((row) => [row.agentId, row.count])));
  const sessionCount = () => [...sessions().values()].reduce((sum, count) => sum + count, 0);
  const modelSpeeds = computed(() => totals().agents.flatMap((agent) =>
    agent.models.filter((model) => model.speed !== null).map((model) => ({ ...model, agentId: agent.agentId })),
  ).sort((a, b) => (b.speed ?? 0) - (a.speed ?? 0)));
  const amount = (usage: UsageTotals) => metric() === "cost" ? usage.cost ?? 0 : totalTokens(usage);
  const rows = computed(() => usageRows(totals(), catalog(), amount));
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
  const agentDetails = (id: string, fraction: number) => {
    const sessionsLabel = sessionLabel(sessions().get(id) ?? 0);
    if (metric() === "tokens") return t("usage.agentDetails", { sessions: sessionsLabel, share: percent(fraction) });
    return amount(total()) ? t("usage.agentCosts", { sessions: sessionsLabel, share: percent(fraction) }) : sessionsLabel;
  };
  const controls = () => (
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
  );
  const machineStatus = () => (
    <>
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
    </>
  );
  const limitRows = (compact: boolean) => (
    <Each of={limited()} key={({ env, agent }) => JSON.stringify([env.envId, agent.agentId])}>
      {(row) => <LimitsCard compact={compact} agent={row().agent} machine={props.machines.length > 1 ? row().env : undefined} now={props.now} />}
    </Each>
  );
  const overview = () => (
    <>
      <Target entry={usageGroups.summary}>
        <SettingGroup raised label={t("usage.group.tokens")} testID="usage-summary">
          <If when={summary()} else={<SettingRow title={statusTitle()} />}>
            <UsageSummary days={days()} />
            <Target entry={usageGroups.calendar}>
              <SettingBlock><UsageCalendar days={days()} /></SettingBlock>
            </Target>
          </If>
          {machineStatus()}
        </SettingGroup>
      </Target>
      <SettingGroup raised label={t("usage.summary.limits")} testID="usage-summary-limits"
        trailing={<Button size="small" label={t("usage.summary.allLimits")} trailing={<Icon name="chevron-right" size={12} tone="3" />}
          onPress={() => props.onTab("limits")} testID="usage-view-limits" />}>
        <If when={!limited().length}><SettingRow title={limitsStatus()} /></If>
        <View class="-ml-px flex-row flex-wrap">{limitRows(true)}</View>
      </SettingGroup>
    </>
  );
  const history = () => (
    <>
      <Target entry={usageGroups.tokens}>
        <SettingGroup
          raised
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
            <UsageOverview total={total()} sessions={sessionCount()} metric={metric()} />
          </If>
          {machineStatus()}
        </SettingGroup>
      </Target>
      <If when={rows().length > 0}>
        <Target entry={usageGroups.trend}>
          <SettingGroup
            raised
            label={t("usage.trend")}
            testID="usage-trend"
            trailing={isWide() ? controls() : undefined}
          >
            <SettingBlock>
              <View class="gap-3 px-1 py-1">
                <If when={!isWide()}>{controls()}</If>
                <UsageTrend series={shownSeries()} buckets={trendBuckets()} now={props.shown?.now ?? props.now} days={props.shown?.days ?? Number(props.period)} metric={metric()} label={seriesOptions().find((option) => option.value === activeSeries())?.label ?? allSeriesLabel()} />
              </View>
            </SettingBlock>
          </SettingGroup>
        </Target>
      </If>
      <If when={rows().length > 0}>
        <Target entry={usageGroups.breakdown}>
          <SettingGroup raised label={t("usage.group.breakdown")} testID="usage-breakdown">
            <SettingBlock>
              <View class="flex-row items-center gap-3">
                <Txt size="small" tone="3" grow lines={1}>{t("usage.agentsLabel")}</Txt>
                <Cell width={64}><Txt size="small" tone="3" lines={1}>{t("usage.tokensLabel")}</Txt></Cell>
                <Cell width={88}><Txt size="small" tone="3" lines={1}>{t("usage.costShort")}</Txt></Cell>
              </View>
            </SettingBlock>
            <Each of={rows()} key={(row) => row.usage.agentId}>
              {(row) => <AgentBreakdown metric={metric()} row={row()} detail={agentDetails(row().usage.agentId, row().share)} amount={amount} />}
            </Each>
          </SettingGroup>
        </Target>
      </If>
      <If when={metric() === "tokens" && modelSpeeds().length > 0}>
        <Target entry={usageGroups.speed}>
          <SettingGroup raised label={t("usage.modelSpeed")} testID="usage-model-speed">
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
      <If when={metric() === "cost"}>
        <Target entry={usageGroups.prices}><UsagePrices machines={props.machines} /></Target>
      </If>
      <View class="pt-4"><Txt size="small" tone="3">{t("usage.pageHint")}</Txt></View>
    </>
  );
  return (
    <View class="w-full" testID="usage-page">
      <SettingsHeader title={isNarrow() ? undefined : t("settings.page.usage")} titleTrailing={props.filter}
        trailing={
          <>
            <Segmented
              testID="usage-tabs"
              label={t("usage.metric")}
              value={props.tab}
              options={[
                { value: "summary", label: t("usage.tab.summary"), testID: "usage-tab-summary" },
                { value: "cost", label: t("usage.costShort"), testID: "usage-tab-cost" },
                { value: "tokens", label: t("usage.tokensLabel"), testID: "usage-tab-tokens" },
                { value: "limits", label: t("usage.tab.limits"), testID: "usage-tab-limits" },
              ]}
              onChange={props.onTab}
            />
            <If when={refreshing()} else={
              <IconButton icon="refresh" label={t("usage.refresh")} disabled={!props.machines.some((env) => env.connection === "online")}
                onPress={props.onRefresh} testID="usage-refresh" />
            }>
              <View class="size-7 items-center justify-center"><Spinner label={t("usage.loading")} testID="usage-refreshing" /></View>
            </If>
          </>
        }
      />
      <Swap value={props.tab} kind="fade">
        <If when={props.tab === "limits"} else={
          <If when={props.tab === "summary"} else={history()}>{overview()}</If>
        }>
          <Target entry={usageGroups.limits}>
            <View testID="usage-limits" class="gap-3 pt-5" accessibilityLabel={t("usage.group.limits")}>
              <If when={offline().length || !limited().length}>
                <SettingCard>
                  <Each of={offline()} key={(env) => env.envId}>
                    {(env) => <SettingRow dense title={environmentName(env())} description={usageStatusLabel.offline()} />}
                  </Each>
                  <If when={!limited().length && !offline().length}>
                    <SettingRow title={limitsStatus()} />
                  </If>
                </SettingCard>
              </If>
              {limitRows(false)}
            </View>
          </Target>
        </If>
      </Swap>
    </View>
  );
}
