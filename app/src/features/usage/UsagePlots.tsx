import { computed, locale, View } from "nsh";
import { t } from "nsh/i18n";
import type { UsageBucketView, UsageDayView } from "../../store/client";
import { Segmented } from "../../ui/Segmented";
import { Txt } from "../../ui/Txt";
import { AreaTrend, CalendarGrid, type CalendarTick, type TrendSeries } from "../../ui/UsageCharts";
import { axisCost, compactNumber, formatCost, heatLevel, heatQuartiles, HISTORY_WEEKS, historyDays, trendSince, trendStarts, trendTotals, type DayTotal, type UsageMetric } from "./usage";

export function UsageMetricSwitch(props: { id: string; value: UsageMetric; onChange: (value: UsageMetric) => void }) {
  return (
    <Segmented
      testID={props.id}
      label={t("usage.metric")}
      value={props.value}
      options={[
        { value: "tokens", label: t("usage.tokensLabel"), testID: `${props.id}-tokens` },
        { value: "cost", label: t("usage.costShort"), testID: `${props.id}-cost` },
      ]}
      onChange={(value) => props.onChange(value === "cost" ? "cost" : "tokens")}
    />
  );
}

function reading(day: DayTotal, metric: UsageMetric): string {
  if (metric === "tokens") return t("usage.tokenCount", { count: compactNumber(day.tokens) });
  if (day.cost === null && day.partial) return t("usage.noPricedRecords");
  return formatCost(day.cost ?? 0, day.partial);
}

export type UsageSeries = TrendSeries & { buckets: UsageBucketView[] };

export function UsageTrend(props: { series: UsageSeries[]; buckets: UsageBucketView[]; now: number; days: number; metric: UsageMetric; label: string }) {
  const points = computed(() => {
    const hourly = props.days === 1;
    const since = trendSince(props.now, props.days);
    const starts = trendStarts(since, props.now, hourly);
    const tick = new Intl.DateTimeFormat(locale(), hourly ? { hour: "numeric" } : { month: "short", day: "numeric" });
    const detail = new Intl.DateTimeFormat(locale(), { month: "short", day: "numeric", ...(hourly ? { hour: "numeric", minute: "numeric", timeZoneName: "shortOffset" } : {}) });
    const totals = trendTotals(props.buckets, starts, since, hourly);
    const series = props.series.map((series) => trendTotals(series.buckets, starts, since, hourly));
    return totals.map((day, index) => {
      let end = 0;
      return {
        label: detail.format(day.day),
        tick: tick.format(day.day),
        detail: reading(day, props.metric),
        value: day[props.metric] ?? 0,
        series: series.map((days) => {
          const row = days[index]!;
          const start = end;
          end += row[props.metric] ?? 0;
          return { start, end, detail: reading(row, props.metric) };
        }),
      };
    });
  });
  return (
    <View class="gap-1.5">
      <AreaTrend
        testID="usage-days"
        points={points()}
        series={props.series}
        label={t("usage.trendSeries", { series: props.label })}
        totalLabel={t("usage.trendTotal")}
        formatTick={(value) => props.metric === "cost" ? axisCost(value) : compactNumber(value)}
      />
      <If when={props.metric === "cost"}><Txt size="small" tone="3">{t("usage.pricedOnly")}</Txt></If>
    </View>
  );
}

export function UsageCalendar(props: { history: UsageDayView[]; now: number; metric: UsageMetric }) {
  const days = computed(() => historyDays(props.history, props.now));
  const months = computed(() => {
    const formatter = new Intl.DateTimeFormat(locale(), { month: "short" });
    const result: CalendarTick[] = [];
    for (const day of days()) {
      if (new Date(day.day).getDate() === 1) result.push({ week: day.week, label: formatter.format(day.day) });
    }
    return result;
  });
  const weekdays = computed(() => {
    const formatter = new Intl.DateTimeFormat(locale(), { weekday: "short" });
    return days().slice(0, 7).map((day) => formatter.format(day.day));
  });
  const cells = computed(() => {
    const formatter = new Intl.DateTimeFormat(locale(), { month: "short", day: "numeric" });
    const quartiles = heatQuartiles(days().map((day) => day[props.metric] ?? 0));
    return days().map((day) => ({
      week: day.week,
      weekday: day.weekday,
      label: formatter.format(day.day),
      detail: t("usage.calendarReading", { tokens: reading(day, "tokens"), cost: reading(day, "cost") }),
      value: heatLevel(day[props.metric] ?? 0, quartiles),
    }));
  });
  return (
    <View class="gap-2">
      <CalendarGrid testID="usage-calendar-grid" cells={cells()} weeks={HISTORY_WEEKS} months={months()} weekdays={weekdays()} label={t("usage.calendar")} less={t("usage.less")} more={t("usage.more")} />
      <If when={props.metric === "cost"}><Txt size="small" tone="3">{t("usage.pricedOnly")}</Txt></If>
    </View>
  );
}
