import { computed, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { firstBy } from "../../lib/collections";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Chevron, disclosure, Reveal } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { tn } from "../../i18n/format";
import { environmentName } from "../../shared/names";
import { agentsIn } from "../../store/session";
import type { EnvironmentView } from "../../store/types";
import { AgentLogo } from "../../ui/AgentLogo";
import { Tip } from "../../ui/Tip";
import { isWide } from "../../ui/layout";
import { SegmentedTabs } from "../../ui/Segmented";
import { Select } from "../../ui/Select";
import { HeadEnd, SettingBlock, SettingGroup, SettingRow, SettingsHeader } from "../../ui/Setting";
import { SkeletonIcon, SkeletonTxt } from "../../ui/Skeleton";
import { StatusLine, type Status } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { StackedBar, UsageDot, UsageShare } from "../../ui/UsageCharts";
import { settingText, Target } from "../settings/rows";
import { targetRow } from "../settings/navigation";
import { usageNote, usageProblem, type UsageReading } from "./reading";
import { UsageLimits } from "./UsageLimits";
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
  64: "w-16 shrink-0 items-end",
  84: "w-21 shrink-0 items-end",
  88: "w-22 shrink-0 items-end",
} as const;

function Cell(props: { width: keyof typeof cellWidths; children: JSX.Element }) {
  return <View class={cellWidths[props.width]}>{props.children}</View>;
}

function Metric(props: { label: string; value: string; loading: boolean; detail?: string; testID?: string; primary?: boolean }) {
  return (
    <View class="min-w-0 gap-1" classList={{ "flex-1": !props.primary || isWide(), "w-full": props.primary && !isWide() }}
      tooltip={props.detail ? <Tip label={props.label} detail={props.detail} /> : undefined}>
      <View class="min-w-0 flex-row items-center gap-1">
        <Txt size="small" tone="3" shrink>{props.label}</Txt>
        <If when={props.detail}><Icon name="info" size={14} tone="4" /></If>
      </View>
      <SkeletonTxt loading={props.loading} bar={props.primary ? "w-28" : "w-16"}
        size={props.primary && !isWide() ? "display" : "hero"} weight="semibold" tabular testID={props.testID}>{props.value}</SkeletonTxt>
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

function UsageOverview(props: { total: UsageTotals; sessions: number; metric: UsageMetric; loading: boolean; note: Status | null }) {
  const total = () => props.total;
  const hit = () => cacheHitRate(total());
  const unpriced = () => total().turns - total().pricedTurns;
  const hasPartial = () => unpriced() > 0 || total().unratedCacheReads > 0;
  const parts = () => [
    { label: t("usage.uncachedInput"), value: Math.max(0, total().input - total().cacheRead - total().cacheWrite) },
    { label: t("usage.price.read"), value: total().cacheRead },
    { label: t("usage.price.write"), value: total().cacheWrite },
    { label: t("usage.price.output"), value: total().output },
  ].map((part) => ({ ...part, detail: props.loading ? undefined : compactNumber(part.value) }));
  const hint = () => {
    if (props.metric === "tokens") return t("usage.pageHint");
    const basis = hasPartial() ? t("usage.costPartialHint") : t("usage.costHint");
    return props.loading || total().turns > 0 ? [unpricedLabel(unpriced()), basis].join(" · ") : basis;
  };
  return (
    <SettingBlock testID={props.loading ? "usage-loading" : "usage-total"} label={props.loading ? t("usage.loading") : undefined}>
      <View class="gap-3.5 px-1 py-1">
        <View class="flex-row flex-wrap items-center gap-y-3" classList={{ "gap-x-4": isWide(), "gap-x-2": !isWide() }}>
          <If when={props.metric === "cost"} else={
            <Metric primary loading={props.loading} label={t("usage.processedTokens")} testID="usage-total-tokens" value={compactNumber(totalTokens(total()))} />
          }>
            <Metric primary loading={props.loading} label={t("usage.costLabel")} testID="usage-total-cost"
              value={formatCost(total().cost, unpriced() > 0)} detail={t("usage.costBasis")} />
          </If>
          <If when={isWide()}><View class="h-10 w-px bg-line-1" /></If>
          <If when={props.metric === "tokens"} else={
            <Metric loading={props.loading} label={t("usage.cacheSavings")} value={formatCost(total().turns > 0 && total().cacheRead === 0 ? 0 : total().savings, total().unratedCacheReads > 0)}
              detail={t("usage.cacheSavingsBasis")} />
          }>
            <Metric loading={props.loading} label={t("usage.cacheHit")} value={hit() === null ? "—" : percent(hit() ?? 0)} detail={t("usage.cacheHitBasis")} />
          </If>
          <View class="h-10 w-px bg-line-1" />
          <Metric loading={props.loading} label={t("usage.sessions")} value={wholeNumber(props.sessions)} />
          <If when={props.metric === "tokens" && (props.loading || total().speed !== null)}>
            <View class="h-10 w-px bg-line-1" />
            <Metric loading={props.loading} label={t("usage.averageSpeed")} value={formatSpeed(total().speed)} detail={timedLabel(total().timedTurns)} />
          </If>
        </View>
        <If when={props.metric === "tokens" && (props.loading || total().turns > 0)}>
          <StackedBar label={t("usage.tokenTypes")} segments={parts()} />
        </If>
        <If when={props.loading || total().turns > 0} else={
          <StatusLine testID="usage-empty" status={props.note} hint={t("usage.empty")} multiline={!isWide()} />
        }>
          <StatusLine testID="usage-note" status={props.note} hint={hint()} multiline={!isWide()} />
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
      <Pressable shape="block" label={[name(), count()].join(" · ")} expanded={state.open()} onPress={state.toggle}
        testID={`usage-expand-${usage().agentId}`}>
        <View class="flex-row items-center gap-3">
          <View class="min-w-0 flex-1 gap-0.5">
            <View class="min-w-0 flex-row items-center gap-2">
              <AgentLogo kind={props.row.info?.kind ?? usage().agentId} size={16} />
              <Txt shrink lines={1} weight="medium">{name()}</Txt>
              <If when={isWide()}><Txt size="small" tone="3">{count()}</Txt></If>
              <Chevron open={state.open()} size={16} tone="4" />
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
      <Reveal open={state.open()} content={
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

function PeriodData(props: { dimmed: boolean; children: JSX.Element }) {
  return <View class="transition-opacity duration-200" classList={{ "opacity-50": props.dimmed }}>{props.children}</View>;
}

function BreakdownSkeleton() {
  return (
    <Each of={["w-24", "w-20", "w-16"]}>
      {(width) => (
        <SettingBlock>
          <View class="flex-row items-center gap-3">
            <View class="min-w-0 flex-1 gap-0.5">
              <View class="flex-row items-center gap-2"><SkeletonIcon /><SkeletonTxt loading bar={width()} /></View>
              <View class="pl-6"><SkeletonTxt loading bar="w-32" size="small" /></View>
            </View>
            <If when={isWide()}><View class="w-1/4 pr-2"><UsageShare hue="other" share={0} /></View></If>
            <View class="shrink-0 flex-row gap-3">
              <Cell width={64}><SkeletonTxt loading bar="w-10" size="small" /></Cell>
              <Cell width={88}><SkeletonTxt loading bar="w-14" size="small" /></Cell>
            </View>
          </View>
        </SettingBlock>
      )}
    </Each>
  );
}

export function UsageDashboard(props: {
  tab: UsageTab;
  onTab: (tab: UsageTab) => void;
  scope?: JSX.Element;
  machines: EnvironmentView[];
  reachable: EnvironmentView[];
  reading: UsageReading;
  dimmed: boolean;
  limitsLoading: boolean;
  refreshing: boolean;
  onRefresh: () => void;
  now: number;
  period: Period;
  onPeriod: (period: Period) => void;
}) {
  const reachable = computed(() => new Set(props.reachable.map(machine => machine.envId)));
  const accounts = computed(() => props.machines.flatMap((env) => {
    const offline = !reachable().has(env.envId);
    return agentsIn(env.envId).map((agent) => ({ env, agent, offline }));
  }));
  const catalog = computed(() => props.machines.flatMap((env) => agentsIn(env.envId)));
  const figures = () => props.reading.figures;
  const summary = () => figures()?.summary;
  const note = () => usageNote(props.reading, (envId) => environmentName(props.machines.find((env) => env.envId === envId), envId));
  const problem = () => usageProblem(props.reading);
  const loading = () => !figures() && !problem();
  const buckets = computed(() => {
    const ids = new Set(catalog().filter((agent) => agent.kind === "fake").map((agent) => agent.agentId));
    return (summary()?.buckets ?? []).filter((bucket) => !ids.has(bucket.agentId));
  });
  const totals = computed(() => summarize(buckets()));
  const total = () => totals().total;
  const metric = (): UsageMetric => props.tab === "cost" ? "cost" : "tokens";
  const readAt = () => figures()?.now ?? props.now;
  const days = computed(() => historyDays(summary()?.history ?? [], readAt()));
  const breakdown = signal<UsageBreakdown>("agent");
  const series = signal("");
  const sessions = computed(() => new Map((summary()?.sessions ?? []).map((row) => [row.agentId, row.count])));
  const sessionCount = computed(() => [...sessions().values()].reduce((sum, count) => sum + count, 0));
  const modelSpeeds = computed(() => totals().agents.flatMap((agent) =>
    agent.models.filter((model) => model.speed !== null).map((model) => ({ ...model, agentId: agent.agentId })),
  ).sort((a, b) => (b.speed ?? 0) - (a.speed ?? 0)));
  const amount = (usage: UsageTotals) => metric() === "cost" ? usage.cost ?? 0 : totalTokens(usage);
  const agents = computed(() => firstBy(catalog(), agent => agent.agentId));
  const rows = computed(() => usageRows(totals(), agents(), amount));
  const emptySearchResult = () => {
    if (loading() || props.tab !== "tokens") return;
    if (!rows().length) return [usageGroups.trend, usageGroups.breakdown].find((entry) => targetRow() === entry.id);
  };
  const agentName = (id: string) => agents().get(id)?.name ?? id;
  const allSeries = computed(() => chartSeries(buckets(), rows(), breakdown(), agentName));
  const allSeriesLabel = () => breakdown() === "model" ? t("usage.allModels") : t("usage.allAgents");
  const seriesOptions = computed(() => [
    { value: "", label: allSeriesLabel() },
    ...allSeries().map((item) => ({ value: item.id, label: item.label, leading: () => <UsageDot hue={item.hue} tint={item.tint} /> })),
  ]);
  const selectedSeries = computed(() => {
    const id = series();
    return id ? allSeries().find(item => item.id === id) : undefined;
  });
  const shownSeries = computed(() => {
    const selected = selectedSeries();
    return selected ? [selected] : allSeries();
  });
  const trendBuckets = computed(() => shownSeries().flatMap((item) => item.buckets));
  const agentDetails = (id: string, fraction: number) => {
    const sessionsLabel = sessionLabel(sessions().get(id) ?? 0);
    if (metric() === "tokens") return t("usage.agentDetails", { sessions: sessionsLabel, share: percent(fraction) });
    return amount(total()) ? t("usage.agentCosts", { sessions: sessionsLabel, share: percent(fraction) }) : sessionsLabel;
  };
  const controls = () => (
    <View class="flex-row flex-wrap items-center gap-2">
      <SegmentedTabs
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
      <Select testID="usage-trend-series" value={selectedSeries()?.id ?? ""} label={t("usage.series")} options={seriesOptions()} onChange={(value) => series.set(value)} />
    </View>
  );
  const limits = (compact: boolean) => (
    <UsageLimits compact={compact} accounts={accounts()} everyMachine={props.machines.length > 1}
      loading={props.limitsLoading} offline={props.reachable.length === 0} now={props.now} />
  );
  const overview = () => (
    <>
      <Target entry={usageGroups.summary}>
        <SettingGroup raised label={t("usage.group.tokens")} testID="usage-summary">
          <If when={problem()} else={
            <>
              <UsageSummary days={days()} loading={loading()} note={note()} />
              <Target entry={usageGroups.calendar}>
                <SettingBlock><UsageCalendar days={days()} loading={loading()} /></SettingBlock>
              </Target>
            </>
          }>
            {(text) => <SettingRow title={text()} testID="usage-problem" />}
          </If>
        </SettingGroup>
      </Target>
      <SettingGroup raised label={t("usage.summary.limits")} testID="usage-summary-limits"
        trailing={<HeadEnd height={24}><Button label={t("usage.summary.allLimits")} trailing={<Icon name="chevron-right" size={16} tone="3" />}
          onPress={() => props.onTab("limits")} testID="usage-view-limits" /></HeadEnd>}>
        {limits(true)}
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
          trailing={<SegmentedTabs
            testID="usage-period"
            label={t("usage.period.label")}
            value={props.period}
            options={PERIODS.map((value) => ({ value, label: periodLabels[value](), testID: `usage-period-${value}` }))}
            onChange={props.onPeriod}
          />}
        >
          <If when={problem()} else={
            <PeriodData dimmed={props.dimmed}>
              <UsageOverview total={total()} sessions={sessionCount()} metric={metric()} loading={loading()} note={note()} />
            </PeriodData>
          }>
            {(text) => <SettingRow title={text()} testID="usage-problem" />}
          </If>
        </SettingGroup>
      </Target>
      <If when={loading() || rows().length > 0}>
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
                <PeriodData dimmed={props.dimmed}>
                  <UsageTrend series={shownSeries()} buckets={trendBuckets()} loading={loading()} now={readAt()} days={figures()?.days ?? Number(props.period)} metric={metric()}
                    label={selectedSeries()?.label ?? allSeriesLabel()} />
                </PeriodData>
              </View>
            </SettingBlock>
          </SettingGroup>
        </Target>
      </If>
      <If when={loading() || rows().length > 0}>
        <Target entry={usageGroups.breakdown}>
          <SettingGroup raised label={t("usage.group.breakdown")} testID="usage-breakdown">
            <SettingBlock>
              <View class="flex-row items-center gap-3">
                <Txt size="small" tone="3" grow lines={1}>{t("usage.agentsLabel")}</Txt>
                <Cell width={64}><Txt size="small" tone="3" lines={1}>{t("usage.tokensLabel")}</Txt></Cell>
                <Cell width={88}><Txt size="small" tone="3" lines={1}>{t("usage.costShort")}</Txt></Cell>
              </View>
            </SettingBlock>
            <If when={loading()} else={
              <PeriodData dimmed={props.dimmed}>
                <Each of={rows()} key={(row) => row.usage.agentId}>
                  {(row) => <AgentBreakdown metric={metric()} row={row()} detail={agentDetails(row().usage.agentId, row().share)} amount={amount} />}
                </Each>
              </PeriodData>
            }>
              <BreakdownSkeleton />
            </If>
          </SettingGroup>
        </Target>
      </If>
      <If when={emptySearchResult()}>
        {(entry) => (
          <Target entry={entry()}>
            <SettingGroup raised label={entry().label()}>
              <SettingRow title={problem() ?? t("usage.empty")} />
            </SettingGroup>
          </Target>
        )}
      </If>
      <If when={metric() === "tokens" && (modelSpeeds().length > 0 || targetRow() === usageGroups.speed.id)}>
        <Target entry={usageGroups.speed}>
          <SettingGroup raised label={t("usage.modelSpeed")} testID="usage-model-speed">
            <If when={modelSpeeds().length > 0} else={
              <SettingBlock>
                <SkeletonTxt loading={loading()} bar="w-48" size="small">{problem() ?? t("usage.noSpeed")}</SkeletonTxt>
              </SettingBlock>
            }>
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
            </If>
          </SettingGroup>
        </Target>
      </If>
      <If when={metric() === "cost"}>
        <Target entry={usageGroups.prices}><UsagePrices machines={props.machines} /></Target>
      </If>
    </>
  );
  return (
    <View class="w-full" testID="usage-page">
      <SettingsHeader title={t("settings.page.usage")}
        trailing={
          <>
            {props.scope}
            <SegmentedTabs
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
            <HeadEnd>
              <IconButton icon="refresh" label={t("usage.refresh")} busy={props.refreshing} disabled={props.reachable.length === 0}
                onPress={props.onRefresh} testID="usage-refresh" />
            </HeadEnd>
          </>
        }
      />
      <If when={props.tab === "limits"} else={
        <If when={props.tab === "summary"} else={history()}>{overview()}</If>
      }>
        <Target entry={usageGroups.limits}>
          <View testID="usage-limits" class="gap-3 pt-5" accessibilityLabel={t("usage.group.limits")}>
            {limits(false)}
          </View>
        </Target>
      </If>
    </View>
  );
}
