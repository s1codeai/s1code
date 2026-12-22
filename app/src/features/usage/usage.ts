import { groupBy } from "../../lib/collections";
import { locale } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import type { AgentView, LimitBudgetView, LimitWindowKind, LimitsView, TurnView, UsageBucketView, UsageDayView } from "../../store/types";
import type { TrendSeries, UsageHue } from "../../ui/UsageCharts";

export type Speed = { last: number; average: number; peak: number; tokens: number; seconds: number };

export type ModelRef = { modelId: string; name: string };

export type LimitRow = {
  kind: LimitWindowKind;
  durationMinutes?: number;
  budget?: LimitBudgetView;
  scope: string | null;
  used: number | null;
  resetsAt: number | null;
};

export type UsageTotals = {
  turns: number;
  input: number;
  output: number;
  cacheRead: number;
  cacheWrite: number;
  savings: number | null;
  unratedCacheReads: number;
  speed: number | null;
  timedTurns: number;
  cost: number | null;
  pricedTurns: number;
};

export type AgentTotals = UsageTotals & { agentId: string; models: (UsageTotals & { modelId: string | null })[] };

export type DayTotal = { day: number; tokens: number; cost: number | null; partial: boolean };
export type PeriodTotal = { tokens: number; requests: number; cost: number | null; partial: boolean };
export type HeatDay = DayTotal & { week: number; weekday: number; requests: number };
export type HeatMetric = UsageMetric | "requests";
export type UsageMetric = "tokens" | "cost";

const MIN_STREAM_MS = 1000;
const HOUR = 3_600_000;
const DAY = 86_400_000;
export const HISTORY_WEEKS = 53;

const EN_UNITS = [
  { threshold: 1e12, suffix: "T" },
  { threshold: 1e9, suffix: "B" },
  { threshold: 1e6, suffix: "M" },
  { threshold: 1e3, suffix: "K" },
] as const;

const ZH_UNITS = [
  { threshold: 1e12, suffix: " 万亿" },
  { threshold: 1e8, suffix: " 亿" },
  { threshold: 1e4, suffix: " 万" },
] as const;

type CompactUnit = { readonly threshold: number; readonly suffix: string };

function decimalsFor(value: number): number {
  if (value < 10) return 2;
  return value < 100 ? 1 : 0;
}

function compactScaled(value: number, units: readonly CompactUnit[], tag: string): string {
  const sign = value < 0 ? "-" : "";
  const abs = Math.abs(value);
  const smallest = units.at(-1);
  if (!smallest || Math.round(abs) < smallest.threshold) {
    return sign + new Intl.NumberFormat(tag, { maximumFractionDigits: 0 }).format(Math.round(abs));
  }
  const found = units.findIndex((unit) => abs >= unit.threshold);
  const index = found < 0 ? units.length - 1 : found;
  let unit = units[index] ?? smallest;
  let scaled = abs / unit.threshold;
  let decimals = decimalsFor(scaled);
  let rounded = Number(scaled.toFixed(decimals));
  const larger = units[index - 1];
  if (larger && rounded * unit.threshold >= larger.threshold) {
    unit = larger;
    scaled = abs / unit.threshold;
    decimals = decimalsFor(scaled);
    rounded = Number(scaled.toFixed(decimals));
  } else {
    decimals = decimalsFor(rounded);
  }
  const formatted = new Intl.NumberFormat(tag, { useGrouping: false, maximumFractionDigits: decimals }).format(rounded);
  return `${sign}${formatted}${unit.suffix}`;
}

export function compactNumber(value: number, tag?: string): string {
  if (!Number.isFinite(value)) return "—";
  const resolved = typeof tag === "string" ? tag : locale();
  return compactScaled(value, resolved.toLowerCase().startsWith("zh") ? ZH_UNITS : EN_UNITS, resolved);
}

export function wholeNumber(value: number, tag?: string): string {
  const resolved = typeof tag === "string" ? tag : locale();
  return new Intl.NumberFormat(resolved, { maximumFractionDigits: 0 }).format(value);
}

export function requestCount(count: number): string {
  return count === 1 ? t("usage.summary.single") : t("usage.summary.count", { n: wholeNumber(count) });
}

export function formatCost(cost: number | null, partial: boolean, tag?: string): string {
  if (cost === null) return "—";
  const resolved = typeof tag === "string" ? tag : locale();
  const dollars = new Intl.NumberFormat(resolved, { style: "currency", currency: "USD", currencyDisplay: "narrowSymbol" });
  const amount = cost > 0 && cost < 0.01 ? t("usage.costBelow", { amount: dollars.format(0.01) }) : dollars.format(cost);
  return partial ? t("usage.costPartial", { amount }) : amount;
}

export function axisCost(value: number): string {
  if (value === 0) return "$0";
  if (value < 0.01) return `$${Number(value.toPrecision(2))}`;
  if (value < 1) return `$${value.toFixed(2)}`;
  if (value < 1000) return Math.abs(value - Math.round(value)) < 1e-6 ? `$${Math.round(value)}` : `$${value.toFixed(2)}`;
  return `$${compactScaled(value, EN_UNITS, "en-US")}`;
}

export function speedRate(speed: number, tag?: string): string {
  const resolved = typeof tag === "string" ? tag : locale();
  const tenths = Math.round(speed * 10) / 10;
  return tenths < 10
    ? new Intl.NumberFormat(resolved, { minimumFractionDigits: 1, maximumFractionDigits: 1 }).format(tenths)
    : wholeNumber(Math.round(speed), resolved);
}

export function formatSpeed(speed: number | null, tag?: string): string {
  if (speed === null || speed <= 0) return "—";
  return t("usage.tokensPerSecond", { rate: speedRate(speed, tag) });
}

function timed(turn: TurnView): boolean {
  return (turn.streamTokens ?? 0) > 0 && (turn.streamMs ?? 0) >= MIN_STREAM_MS;
}

export function speedOf(turns: TurnView[]): Speed | null {
  const measured = turns.filter(timed);
  const last = measured.at(-1);
  if (!last) return null;
  const tokens = measured.reduce((sum, turn) => sum + (turn.streamTokens ?? 0), 0);
  const seconds = measured.reduce((sum, turn) => sum + (turn.streamMs ?? 0), 0) / 1000;
  const lastSeconds = (last.streamMs ?? 0) / 1000;
  const peak = Math.max(...measured.map((turn) => (turn.streamTokens ?? 0) / ((turn.streamMs ?? 0) / 1000)));
  return { last: (last.streamTokens ?? 0) / lastSeconds, average: tokens / seconds, peak, tokens: last.streamTokens ?? 0, seconds: lastSeconds };
}

function modelKey(value: string): string {
  return value.trim().toLowerCase().replace(/\[[^\]]*\]$/, "").replace(/^.*\//, "").replace(/[\s._:]+/g, "-")
    .replace(/^claude-/, "").replace(/-\d{8}$/, "");
}

export function ranOn(model: ModelRef, actual: string): boolean {
  const ran = modelKey(actual);
  const id = modelKey(model.modelId);
  if (ran === id || ran === modelKey(model.name)) return true;
  return id !== "" && !/\d/.test(id) && ran.split("-").includes(id);
}

export function modelSpeed(turns: TurnView[], model: ModelRef | undefined): Speed | null {
  return model ? speedOf(turns.filter((turn) => turn.modelId != null && ranOn(model, turn.modelId))) : null;
}

const SCOPE_FILLER = new Set(["and", "model", "models"]);

function words(value: string): string[] {
  return value.toLowerCase().split(/[^a-z0-9.]+/).filter((word) => word && !SCOPE_FILLER.has(word));
}

function scopeCovers(scope: string, model: ModelRef): boolean {
  const key = modelKey(scope);
  if (key === modelKey(model.modelId) || key === modelKey(model.name)) return true;
  const own = new Set(words(`${model.modelId} ${model.name}`));
  return words(scope).some((word) => own.has(word));
}

export function modelLimitRows(limits: LimitsView | null | undefined, now: number, models: ModelRef[], selected: ModelRef | undefined): LimitRow[] {
  return limitRows(limits, now).filter((row) => {
    const scope = row.scope;
    if (!scope || !selected || scopeCovers(scope, selected)) return true;
    return !models.some((model) => scopeCovers(scope, model));
  });
}

export function limitGroups(limits: LimitsView | null | undefined, now: number) {
  const rows: LimitRow[] = (limits?.windows ?? []).map((window) => {
    const expired = window.resetsAt != null && window.resetsAt <= now;
    return {
      kind: window.kind,
      ...(window.durationMinutes != null ? { durationMinutes: window.durationMinutes } : {}),
      ...(window.budget ? { budget: window.budget } : {}),
      scope: window.scope ?? null,
      used: expired ? null : window.usedPercent,
      resetsAt: expired ? null : window.resetsAt ?? null,
    };
  });
  return [...groupBy(rows, (row) => row.scope)].map(([scope, windows]) => ({ scope, windows }));
}

export function limitRows(limits: LimitsView | null | undefined, now: number): LimitRow[] {
  return limitGroups(limits, now).flatMap((group) => group.windows);
}

export function tightestLimit(limits: LimitsView | null | undefined, now: number): (LimitRow & { used: number }) | undefined {
  const known = limitRows(limits, now).flatMap((row) => row.used === null ? [] : [{ ...row, used: row.used ?? 0 }]);
  return known.reduce<(LimitRow & { used: number }) | undefined>((tightest, row) => !tightest || row.used > tightest.used ? row : tightest, undefined);
}

function sessionLabel(minutes?: number) {
  if (!minutes) return t("usage.window.session");
  if (minutes % 1440 === 0) return t("usage.window.days", { n: minutes / 1440 });
  if (minutes % 60 === 0) return t("usage.window.hours", { n: minutes / 60 });
  return t("usage.window.minutes", { n: minutes });
}

const windowLabels: Record<LimitWindowKind, (row: LimitRow, short: boolean) => string> = {
  session: (row) => sessionLabel(row.durationMinutes),
  fiveHour: (_, short) => short ? t("usage.window.shortFiveHour") : t("usage.window.fiveHour"),
  weekly: () => t("usage.window.week"),
  monthly: (row) => row.scope === "credits" ? t("usage.window.credit") : t("usage.window.monthly"),
  budget: (row, short) => {
    if (!row.budget) return t("usage.budget.title");
    const kind = row.budget.shared ? t("usage.budget.shared") : t("usage.budget.individual");
    if (short) return kind;
    return [t("usage.budget.title"), kind, row.budget.mostUsed && t("usage.budget.mostUsed")].filter(Boolean).join(" · ");
  },
};

export function windowScope(scope: string | null): string {
  if (scope === "Gemini Models") return t("usage.scope.gemini");
  if (scope === "Claude and GPT models") return t("usage.scope.claudeGpt");
  return scope && scope !== "credits" ? scope : "";
}

export function windowPeriod(row: LimitRow, short: boolean): string {
  return windowLabels[row.kind](row, short);
}

export function windowLabel(row: LimitRow, compact = false): string {
  if (compact && row.kind === "weekly") return t("usage.window.weekly");
  const period = windowPeriod(row, compact || (row.kind === "fiveHour" && !!row.scope));
  if (row.kind === "budget") return [period, row.scope ?? t("usage.budget.all")].join(" · ");
  return [windowScope(row.scope), period].filter(Boolean).join(" · ");
}

export function resetsIn(at: number, now: number): string {
  const minutes = Math.max(1, Math.round((at - now) / 60_000));
  if (minutes < 60) return t("usage.resetsMinutes", { m: minutes });
  const hours = Math.floor(minutes / 60);
  if (hours < 24) {
    const rest = minutes % 60;
    return rest === 0 ? t("usage.resetsHoursOnly", { h: hours }) : t("usage.resetsHours", { h: hours, m: rest });
  }
  const days = Math.floor(hours / 24);
  return hours % 24 === 0 ? tn("usage.resetsDays", days) : t("usage.resetsDaysHours", { d: days, h: hours % 24 });
}

function totalsOf(buckets: UsageBucketView[]): UsageTotals {
  let turns = 0;
  let input = 0;
  let output = 0;
  let cacheRead = 0;
  let cacheWrite = 0;
  let savings: number | null = null;
  let unratedCacheReads = 0;
  let timedTurns = 0;
  let ms = 0;
  let streamed = 0;
  let cost = 0;
  let pricedTurns = 0;
  for (const bucket of buckets) {
    turns += bucket.turns;
    input += bucket.inputTokens;
    output += bucket.outputTokens;
    cacheRead += bucket.cacheReadTokens ?? 0;
    cacheWrite += bucket.cacheWriteTokens ?? 0;
    if (bucket.cacheSavingsUsd != null) savings = (savings ?? 0) + bucket.cacheSavingsUsd;
    unratedCacheReads += bucket.unratedCacheReads ?? 0;
    timedTurns += bucket.timedTurns ?? 0;
    ms += bucket.streamMs;
    streamed += bucket.streamTokens;
    cost += bucket.costUsd ?? 0;
    pricedTurns += bucket.pricedTurns ?? 0;
  }
  return { turns, input, output, cacheRead, cacheWrite, savings, unratedCacheReads, timedTurns, cost: pricedTurns > 0 ? cost : null, pricedTurns, speed: ms >= MIN_STREAM_MS && streamed > 0 ? streamed / (ms / 1000) : null };
}

export function totalTokens(usage: UsageTotals): number {
  return usage.input + usage.output;
}

export function shareOf(part: number, total: number): number {
  return total > 0 ? part / total : 0;
}

export function cacheHitRate(usage: UsageTotals): number | null {
  return usage.input > 0 ? shareOf(usage.cacheRead, usage.input) : null;
}

export function percent(share: number, tag?: string): string {
  const resolved = typeof tag === "string" ? tag : locale();
  const whole = new Intl.NumberFormat(resolved, { style: "percent", maximumFractionDigits: 0 });
  if (share <= 0) return whole.format(0);
  if (share >= 1) return whole.format(1);
  const fixed = new Intl.NumberFormat(resolved, { style: "percent", minimumFractionDigits: 1, maximumFractionDigits: 1 });
  if (share < 0.001) return t("usage.costBelow", { amount: fixed.format(0.001) });
  const rounded = Math.round(share * 1000) / 1000;
  return rounded >= 1 ? whole.format(1) : fixed.format(rounded);
}

function byTokens(a: UsageTotals, b: UsageTotals): number {
  return totalTokens(b) - totalTokens(a);
}

export function summarize(buckets: UsageBucketView[]): { total: UsageTotals; agents: AgentTotals[] } {
  const agents = [...groupBy(buckets, (bucket) => bucket.agentId)].map(([agentId, rows]) => ({
    agentId,
    ...totalsOf(rows),
    models: [...groupBy(rows, (bucket) => bucket.modelId ?? null)].map(([modelId, modelRows]) => ({ modelId, ...totalsOf(modelRows) })).sort(byTokens),
  }));
  return { total: totalsOf(buckets), agents: agents.sort(byTokens) };
}

function shiftDay(ms: number, days: number): number {
  const date = new Date(ms);
  return new Date(date.getFullYear(), date.getMonth(), date.getDate() + days).getTime();
}

function calendarDay(ms: number): number {
  const date = new Date(ms);
  return Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()) / DAY;
}

function dayStarts(since: number, now: number): number[] {
  const days = [];
  for (let day = shiftDay(since, 0); day <= now; day = shiftDay(day, 1)) days.push(day);
  return days;
}

function hourStart(ms: number): number {
  const date = new Date(ms);
  const minute = ms - date.getSeconds() * 1000 - date.getMilliseconds();
  let start = minute - date.getMinutes() * 60_000;
  while (new Date(start).getTimezoneOffset() !== date.getTimezoneOffset()) start += 60_000;
  return start;
}

function hourStarts(since: number, now: number): number[] {
  const hours = [];
  for (let hour = hourStart(now); ; hour = hourStart(hour - 1)) {
    hours.push(hour);
    if (hour <= since) break;
  }
  return hours.reverse();
}

export function trendSince(now: number, days: number): number {
  if (days === 1) return now - DAY;
  const since = new Date(now);
  since.setDate(since.getDate() - days);
  return since.getTime();
}

export function trendStarts(since: number, now: number, hourly: boolean): number[] {
  return hourly ? hourStarts(since, now) : dayStarts(since, now);
}

export function trendTotals(buckets: UsageBucketView[], starts: number[], since: number, hourly: boolean): DayTotal[] {
  const grouped = groupBy(buckets, (bucket) => {
    if (bucket.start != null) return bucket.start;
    const time = Math.max(since, bucket.hour * HOUR);
    return hourly ? hourStart(time) : shiftDay(time, 0);
  });
  return starts.map((day) => {
    const total = totalsOf(grouped.get(day) ?? []);
    return { day, tokens: totalTokens(total), cost: total.cost, partial: total.pricedTurns < total.turns };
  });
}

export function historyStart(now: number): number {
  const weekday = (new Date(now).getDay() + 6) % 7;
  return shiftDay(now, -weekday - (HISTORY_WEEKS - 1) * 7);
}

export function historyStarts(now: number): number[] {
  return dayStarts(historyStart(now), now);
}

export function historyDays(history: UsageDayView[], now: number): HeatDay[] {
  const first = calendarDay(historyStart(now));
  const byDay = new Map(history.map((row) => [row.start == null ? row.day : calendarDay(row.start), row]));
  return historyStarts(now).map((day) => {
    const localDay = calendarDay(day);
    const index = localDay - first;
    const row = byDay.get(localDay);
    return {
      day,
      week: Math.floor(index / 7),
      weekday: index % 7,
      tokens: row?.tokens ?? 0,
      requests: row?.turns ?? 0,
      cost: row?.costUsd ?? null,
      partial: row != null && row.pricedTurns < row.turns,
    };
  });
}

export function periodTotal(days: HeatDay[], count: number): PeriodTotal {
  let tokens = 0;
  let requests = 0;
  let cost: number | null = null;
  let partial = false;
  for (const day of days.slice(-count)) {
    tokens += day.tokens;
    requests += day.requests;
    if (day.cost !== null) cost = (cost ?? 0) + day.cost;
    partial ||= day.partial;
  }
  return { tokens, requests, cost: partial ? cost : cost ?? 0, partial };
}

export function heatQuartiles(values: number[]): number[] {
  const positive = values.filter((value) => value > 0).sort((a, b) => a - b);
  return [0.25, 0.5, 0.75].map((fraction) => positive[Math.ceil(positive.length * fraction) - 1] ?? 0);
}

export function heatLevel(value: number, quartiles: number[]): number {
  return value > 0 ? 1 + quartiles.filter((threshold) => value > threshold).length : 0;
}

export type UsageSeries = TrendSeries & { buckets: UsageBucketView[] };
export type UsageBreakdown = "agent" | "model";
export type UsageRow = { usage: AgentTotals; info: AgentView | undefined; hue: UsageHue; share: number };

export function usageHue(id: string, kind?: string): UsageHue {
  const key = kind ?? id;
  return key === "claude" || key === "codex" || key === "agy" ? key : "other";
}

export function usageRows(totals: { total: UsageTotals; agents: AgentTotals[] }, catalog: ReadonlyMap<string, AgentView>, amount: (usage: UsageTotals) => number): UsageRow[] {
  const rank = (left: UsageTotals, right: UsageTotals) => amount(right) - amount(left);
  return totals.agents.filter((row) => row.turns > 0).sort(rank).map((agent) => {
    const info = catalog.get(agent.agentId);
    const usage = { ...agent, models: agent.models.filter((model) => model.turns > 0).sort(rank) };
    return { usage, info, hue: usageHue(agent.agentId, info?.kind), share: shareOf(amount(agent), amount(totals.total)) };
  });
}

export function chartSeries(buckets: UsageBucketView[], rows: UsageRow[], breakdown: UsageBreakdown, agentName: (id: string) => string): UsageSeries[] {
  const byAgent = groupBy(buckets, (bucket) => bucket.agentId);
  return rows.flatMap<UsageSeries>(({ usage, hue }) => {
    const agent = usage.agentId;
    const records = byAgent.get(agent) ?? [];
    if (breakdown === "agent") return [{ id: agent, label: agentName(agent), hue, buckets: records }];
    const byModel = groupBy(records, (bucket) => bucket.modelId ?? null);
    return usage.models.map(({ modelId }, tint) => ({
      id: JSON.stringify([agent, modelId]),
      label: modelId ?? t("usage.unknownModel"),
      hue,
      tint,
      buckets: byModel.get(modelId) ?? [],
    }));
  });
}
