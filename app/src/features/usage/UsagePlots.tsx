import { computed, locale, signal, View } from "nsh";
import { t } from "nsh/i18n";
import type { UsageBucketView } from "../../store/types";
import { Icon } from "../../ui/Icon";
import { SegmentedTabs } from "../../ui/Segmented";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { BarTrend, CalendarGrid, type CalendarTick } from "../../ui/UsageCharts";
import { axisCost, compactNumber, formatCost, heatLevel, heatQuartiles, HISTORY_WEEKS, periodTotal, requestCount, trendSince, trendStarts, trendTotals, type DayTotal, type HeatDay, type HeatMetric, type PeriodTotal, type UsageMetric, type UsageSeries } from "./usage";

function reading(day: DayTotal | PeriodTotal, metric: UsageMetric): string {
  if (metric === "tokens") return t("usage.tokenCount", { count: compactNumber(day.tokens, "requests" in day ? "en" : undefined) });
  if (day.cost === null && day.partial) return t("usage.noPricedRecords");
  return formatCost(day.cost ?? 0, day.partial);
}

export function UsageTrend(props: { series: UsageSeries[]; buckets: UsageBucketView[]; loading: boolean; now: number; days: number; metric: UsageMetric; label: string }) {
  const points = computed(() => {
    const hourly = props.days === 1;
    const since = trendSince(props.now, props.days);
    const starts = trendStarts(since, props.now, hourly);
    const tick = new Intl.DateTimeFormat(locale(), hourly ? { hour: "numeric" } : { month: "short", day: "numeric" });
    const detail = new Intl.DateTimeFormat(locale(), { month: "short", day: "numeric", ...(hourly ? { hour: "numeric", minute: "numeric", timeZoneName: "shortOffset" } : {}) });
    const totals = trendTotals(props.buckets, starts, since, hourly);
    const series = props.series.map((series) => trendTotals(series.buckets, starts, since, hourly));
    return totals.map((day, index) => ({
      label: detail.format(day.day),
      tick: tick.format(day.day),
      detail: reading(day, props.metric),
      value: day[props.metric] ?? 0,
      series: series.map((days) => {
        const row = days[index];
        return { value: row?.[props.metric] ?? 0, detail: row ? reading(row, props.metric) : "" };
      }),
    }));
  });
  return (
    <View class="gap-1.5">
      <BarTrend
        testID="usage-days"
        points={points()}
        series={props.series}
        loading={props.loading}
        label={t("usage.trendSeries", { series: props.label })}
        totalLabel={t("usage.trendTotal")}
        note={props.metric === "cost" ? t("usage.pricedOnly") : undefined}
        formatTick={(value) => props.metric === "cost" ? axisCost(value) : compactNumber(value)}
      />
    </View>
  );
}

export function UsageCalendar(props: { days: HeatDay[]; loading: boolean }) {
  const metric = signal<HeatMetric>("tokens");
  const total = computed(() => periodTotal(props.days, props.days.length));
  const totalLabel = () => {
    const key = metric();
    const usage = key === "requests" ? requestCount(total().requests) : reading(total(), key);
    return t("usage.summary.history", { usage });
  };
  const months = computed(() => {
    const formatter = new Intl.DateTimeFormat(locale(), { month: "short" });
    const result: CalendarTick[] = [];
    for (const day of props.days) {
      if (new Date(day.day).getDate() === 1) result.push({ week: day.week, label: formatter.format(day.day) });
    }
    return result;
  });
  const weekdays = computed(() => {
    const formatter = new Intl.DateTimeFormat(locale(), { weekday: "short" });
    return props.days.slice(0, 7).map((day) => formatter.format(day.day));
  });
  const cells = computed(() => {
    const formatter = new Intl.DateTimeFormat(locale(), { month: "short", day: "numeric" });
    const quartiles = heatQuartiles(props.days.map((day) => day[metric()] ?? 0));
    return props.days.map((day) => ({
      week: day.week,
      weekday: day.weekday,
      label: formatter.format(day.day),
      detail: t("usage.calendarReading", { tokens: reading(day, "tokens"), requests: requestCount(day.requests), cost: reading(day, "cost") }),
      value: heatLevel(day[metric()] ?? 0, quartiles),
    }));
  });
  return (
    <View class="gap-3 px-1 py-1" testID="usage-calendar">
      <View class="flex-row flex-wrap items-center justify-between gap-2">
        <View class="gap-0.5">
          <View class="flex-row items-center gap-1">
            <Txt weight="medium">{t("usage.calendar")}</Txt>
            <View tooltip={<Tip label={t("usage.summary.requestBasis")} placement="top" />}>
              <Icon name="info" size={14} tone="4" />
            </View>
          </View>
          <Txt size="small" tone="3">{t("usage.summary.calendar")}</Txt>
        </View>
        <SegmentedTabs testID="usage-heat-metric" label={t("usage.calendar")} value={metric()}
          options={[
            { value: "tokens", label: t("usage.tokensLabel"), testID: "usage-heat-tokens" },
            { value: "requests", label: t("usage.summary.requests"), testID: "usage-heat-requests" },
            { value: "cost", label: t("usage.costShort"), testID: "usage-heat-cost" },
          ]}
          onChange={(value) => metric.set(value)} />
      </View>
      <CalendarGrid testID="usage-calendar-grid" cells={cells()} weeks={HISTORY_WEEKS} months={months()} weekdays={weekdays()}
        label={t("usage.calendar")} less={t("usage.less")} more={t("usage.more")} total={props.loading ? undefined : totalLabel()} />
      <If when={metric() === "cost" && total().partial}><Txt size="small" tone="3">{t("usage.pricedOnly")}</Txt></If>
    </View>
  );
}
