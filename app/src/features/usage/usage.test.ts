import { expect, test } from "nsh/test";
import type { TurnView, UsageBucketView, UsageStatus, UsageView } from "../../store/types";
import { lostMachines, usageMachineNote, usageNote, usageProblem, type UsageReading } from "./reading";
import { axisCost, cacheHitRate, chartSeries, compactNumber, formatCost, formatSpeed, heatLevel, heatQuartiles, historyDays, historyStart, limitGroups, limitRows, modelLimitRows, modelSpeed, percent, periodTotal, ranOn, resetsIn, shareOf, speedOf, summarize, tightestLimit, totalTokens, trendStarts, trendTotals, usageRows, windowLabel } from "./usage";

const turn = (streamTokens: number | null, streamMs: number | null, modelId: string | null = null): TurnView =>
  ({ turnId: "t", startedAt: 0, endedAt: 1, contextTokens: null, contextWindow: null, outputTokens: 5_000, streamTokens, streamMs, modelId, checkpointFiles: null }) as TurnView;

const summary = { buckets: [], history: [], sessions: [] };

function usageReading(statuses: Record<string, UsageStatus>, answered: boolean, kept = answered): UsageReading {
  const machines = Object.entries(statuses).map(([envId, status]) => ({ envId, status }));
  const view: UsageView = { summary: answered ? summary : null, machines, duplicateSources: [] };
  return { machines: "", view, figures: kept ? { now: 0, days: 7, summary } : null };
}

const noteOf = (reading: UsageReading) => usageNote(reading, (envId) => envId);

test("a complete reading needs no note and an incomplete one names what is missing", () => {
  expect(noteOf({ machines: "", view: null, figures: null })).toBeNull();
  expect(noteOf(usageReading({ mac: "ready", box: "ready" }, true))).toBeNull();
  expect(noteOf(usageReading({ mac: "ready", box: "loading" }, true))).toEqual({ tone: "busy", text: "Still reading box" });
  expect(noteOf(usageReading({ mac: "partial" }, true))).toEqual({ tone: "warning", text: "Some logs could not be read" });
  expect(noteOf(usageReading({ mac: "partial", box: "offline", lab: "updateRequired", hub: "loading" }, true)))
    .toEqual({ tone: "warning", text: "Not counted: box, lab" });
});

test("a failed refresh keeps the last figures and only an empty page reports a problem", () => {
  const kept = usageReading({ mac: "offline" }, false, true);
  expect(noteOf(kept)).toEqual({ tone: "warning", text: "Couldn’t refresh. Showing the last reading." });
  expect(usageProblem(kept)).toBeUndefined();
  expect(usageProblem({ machines: "", view: null, figures: null })).toBeUndefined();
  expect(usageProblem(usageReading({ mac: "offline", box: "offline" }, false))).toBe("Offline. Usage shows again once it reconnects.");
  expect(usageProblem(usageReading({ mac: "offline", box: "error" }, false))).toBe("Couldn’t load usage");
});

test("only a machine leaving the last reading counts as lost", () => {
  expect(lostMachines(["mac", "box"], ["mac"])).toBe(true);
  expect(lostMachines(["box"], [])).toBe(true);
  expect(lostMachines(["mac", "box"], ["mac", "box"])).toBe(false);
  expect(lostMachines(["mac"], ["mac", "box"])).toBe(false);
  expect(lostMachines(["mac", "box"], ["lab"])).toBe(false);
  expect(lostMachines([], [])).toBe(false);
});

test("the machine menu explains only machines that are not fully counted", () => {
  const { view } = usageReading({ mac: "ready", box: "updateRequired", lab: "loading" }, true);
  expect(["mac", "box", "lab", "gone"].map((envId) => usageMachineNote(view, envId))).toEqual([undefined, "Update required", undefined, undefined]);
});

test("speed uses the last measured turn and the weighted session average", () => {
  expect(speedOf([turn(null, null), turn(10, 100)])).toBeNull();
  const speed = speedOf([turn(600, 10_000), turn(300, 2_000), turn(50, null)])!;
  expect(speed.last).toBe(150);
  expect(speed.tokens).toBe(300);
  expect(speed.average).toBe(900 / 12);
  expect(speed.peak).toBe(150);
});

test("a picker model matches the model id its turns report", () => {
  const opus = { modelId: "opus", name: "Opus 5.5" };
  const sonnet = { modelId: "sonnet[1m]", name: "Sonnet 5.5" };
  const codex = { modelId: "gpt-5.5-codex", name: "gpt-5.5-codex" };
  expect(ranOn(opus, "claude-opus-5-5")).toBe(true);
  expect(ranOn(opus, "claude-sonnet-5-5")).toBe(false);
  expect(ranOn(sonnet, "claude-sonnet-5-5")).toBe(true);
  expect(ranOn(codex, "gpt-5.5-codex")).toBe(true);
  expect(ranOn(codex, "gpt-5.5")).toBe(false);
  expect(ranOn({ modelId: "anthropic/claude-haiku-4-5", name: "Claude Haiku 4.5" }, "claude-haiku-4-5-20251001")).toBe(true);
  const speed = modelSpeed([turn(600, 2_000, "claude-opus-5-5"), turn(900, 3_000, "claude-sonnet-5-5"), turn(400, 2_000, null)], opus)!;
  expect(speed.last).toBe(300);
  expect(modelSpeed([turn(900, 3_000, "claude-sonnet-5-5")], opus)).toBeNull();
});

test("limits follow the selected model and keep account-wide windows", () => {
  const claude = [{ modelId: "opus", name: "Opus 5.5" }, { modelId: "sonnet", name: "Sonnet 5.5" }, { modelId: "fable", name: "Fable 5.2" }];
  const limits = { updatedAt: 0, windows: [
    { kind: "fiveHour" as const, usedPercent: 10 },
    { kind: "weekly" as const, usedPercent: 20 },
    { kind: "weekly" as const, scope: "Opus", usedPercent: 30 },
    { kind: "weekly" as const, scope: "Fable", usedPercent: 40 },
    { kind: "weekly" as const, scope: "OAuth", usedPercent: 50 },
  ] };
  expect(modelLimitRows(limits, 0, claude, claude[0]).map((row) => row.used)).toEqual([10, 20, 30, 50]);
  expect(modelLimitRows(limits, 0, claude, claude[1]).map((row) => row.used)).toEqual([10, 20, 50]);
  const agy = [{ modelId: "gemini-3-pro", name: "Gemini 3 Pro" }, { modelId: "claude-sonnet-4-5", name: "Claude Sonnet 4.5" }];
  const groups = { updatedAt: 0, windows: [
    { kind: "weekly" as const, scope: "Gemini Models", usedPercent: 5 },
    { kind: "weekly" as const, scope: "Claude and GPT models", usedPercent: 60 },
  ] };
  expect(modelLimitRows(groups, 0, agy, agy[0]).map((row) => row.used)).toEqual([5]);
  expect(modelLimitRows(groups, 0, agy, agy[1]).map((row) => row.used)).toEqual([60]);
  expect(modelLimitRows(groups, 0, agy, undefined)).toHaveLength(2);
});

test("an expired limit stays unknown until the next snapshot", () => {
  const rows = limitRows({ plan: "max", updatedAt: 0, windows: [
    { kind: "fiveHour", scope: null, usedPercent: 80, resetsAt: 50 },
    { kind: "weekly", scope: "Fable", usedPercent: 93, resetsAt: 500 },
  ] }, 100);
  expect(rows).toEqual([
    { kind: "fiveHour", scope: null, used: null, resetsAt: null },
    { kind: "weekly", scope: "Fable", used: 93, resetsAt: 500 },
  ]);
  expect(limitRows(null, 100)).toEqual([]);
});

test("the tightest limit is the fullest window that is still known", () => {
  const limits: Parameters<typeof tightestLimit>[0] = { plan: "max", updatedAt: 0, windows: [
    { kind: "fiveHour", scope: null, usedPercent: 40, resetsAt: 200 },
    { kind: "weekly", scope: null, usedPercent: 73, resetsAt: 900 },
  ] };
  expect(tightestLimit(limits, 100)?.kind).toBe("weekly");
  expect(tightestLimit(limits, 950)).toBeUndefined();
  expect(tightestLimit(null, 100)).toBeUndefined();
});

test("each model group keeps its own session and weekly limits", () => {
  const rows = limitRows({ updatedAt: 10, windows: [
    { kind: "fiveHour", scope: "Gemini", usedPercent: 0 },
    { kind: "fiveHour", scope: "Claude and GPT", usedPercent: 5 },
    { kind: "weekly", scope: "Gemini", usedPercent: 20 },
    { kind: "weekly", scope: "Claude and GPT", usedPercent: 30 },
  ] }, 10);
  expect(rows.map((row) => row.used)).toEqual([0, 20, 5, 30]);
  expect(resetsIn(27 * 3_600_000, 0)).toBe("Resets in 1d 3h");
});

test("quota labels use the reported durations and do not infer model entitlements", () => {
  const groups = limitGroups({ updatedAt: 20, windows: [
    { kind: "session", durationMinutes: 15, usedPercent: 10 },
    { kind: "session", durationMinutes: 60, usedPercent: 15 },
    { kind: "session", durationMinutes: 1440, usedPercent: 32 },
    { kind: "session", usedPercent: 45 },
    { kind: "monthly", usedPercent: 0 },
    { kind: "monthly", scope: "credits", usedPercent: 80 },
  ] }, 20);
  expect(groups.map((group) => group.scope)).toEqual([null, "credits"]);
  expect(groups.flatMap((group) => group.windows.map((row) => windowLabel(row))))
    .toEqual(["15 min", "1h", "1d", "Session", "Monthly", "Monthly credits"]);
  expect(limitGroups({ updatedAt: 20, plan: "plus", windows: [] }, 20)).toEqual([]);
});

test("Go windows and Console budgets keep their own scope and exhaustion state", () => {
  const rows = limitRows({ updatedAt: 20, windows: [
    { kind: "fiveHour", usedPercent: 15, scope: "Go" },
    { kind: "weekly", usedPercent: 100, scope: "Go" },
    { kind: "monthly", usedPercent: 12, scope: "Go" },
    { kind: "budget", usedPercent: 100, budget: { id: "all", shared: true, mostUsed: false } },
    { kind: "budget", scope: "Model A", usedPercent: 35, budget: { id: "a", shared: false, mostUsed: false } },
  ] }, 20);
  expect(rows.map((row) => windowLabel(row))).toEqual([
    "Go · 5h", "Go · Weekly", "Go · Monthly", "Console budget · Shared · All spend", "Console budget · Personal · Model A",
  ]);
  expect(rows.map((row) => row.used)).toEqual([15, 100, 12, 100, 35]);
});

test("buckets sum per agent and per local day", () => {
  const hour = Math.floor(new Date(2026, 11, 5, 10).getTime() / 3_600_000);
  const bucket = (agentId: string, h: number, input: number, output: number, streamMs: number): UsageBucketView =>
    ({ agentId, modelId: null, hour: h, start: null, turns: 1, inputTokens: input, outputTokens: output, streamMs, streamTokens: streamMs > 0 ? output : 0, costUsd: null, pricedTurns: 0, cacheReadTokens: 0, cacheWriteTokens: 0, timedTurns: 0, cacheSavingsUsd: null, unratedCacheReads: 0 });
  const buckets = [
    { ...bucket("claude", hour, 1000, 100, 2000), modelId: "claude-sonnet-4-6", costUsd: 0.05, pricedTurns: 1, cacheReadTokens: 800, cacheWriteTokens: 120, cacheSavingsUsd: 0.02, timedTurns: 1 },
    bucket("codex", hour + 1, 5000, 300, 0),
    { ...bucket("claude", hour + 24, 10, 10, 1000), modelId: "model-without-pricing" },
  ];
  const { total, agents } = summarize(buckets);
  expect(total.turns).toBe(3);
  expect(totalTokens(total)).toBe(6420);
  expect(total.cacheRead).toBe(800);
  expect(total.cacheWrite).toBe(120);
  expect(cacheHitRate(total)).toBe(800 / 6010);
  expect(total.savings).toBe(0.02);
  expect(total.timedTurns).toBe(1);
  expect(shareOf(totalTokens(agents[0]!), totalTokens(total))).toBe(5300 / 6420);
  expect(total.speed).toBe(110 / 3);
  expect(total.cost).toBe(0.05);
  expect(total.pricedTurns).toBe(1);
  expect(agents[0]?.cost).toBeNull();
  expect(agents[1]?.models.map((model) => model.cost)).toEqual([0.05, null]);
  expect(agents.map((a) => a.agentId)).toEqual(["codex", "claude"]);
  expect(agents[0]!.speed).toBeNull();
  const tokens = usageRows({ total, agents }, new Map(), totalTokens);
  const costs = usageRows({ total, agents }, new Map(), (row) => row.cost ?? 0);
  expect(chartSeries(buckets, tokens, "agent", (id) => id).map((row) => row.id)).toEqual(["codex", "claude"]);
  expect(costs.map((row) => row.usage.agentId)).toEqual(["claude", "codex"]);
  const models = chartSeries(buckets, costs, "model", (id) => id);
  expect(models[0]?.label).toBe("claude-sonnet-4-6");
  expect(models[0]?.buckets).toEqual([buckets[0]]);
  expect(models[1]?.label).toBe("model-without-pricing");
  const since = new Date(2026, 11, 4, 12).getTime();
  const days = trendTotals(buckets, trendStarts(since, new Date(2026, 11, 6, 23).getTime(), false), since, false);
  expect(days.map((d) => d.tokens)).toEqual([0, 6400, 20]);
  expect(days.map((d) => [d.cost, d.partial])).toEqual([[null, false], [0.05, true], [null, true]]);
});

test("the local heatmap aligns Monday to row one and omits future cells", () => {
  const now = new Date(2026, 11, 2, 23).getTime();
  const first = historyStart(now);
  const result = historyDays([
    { day: 0, start: first, tokens: 21, turns: 1, costUsd: 0.02, pricedTurns: 1 },
    { day: 0, start: new Date(2026, 11, 2).getTime(), tokens: 24, turns: 2, costUsd: null, pricedTurns: 0 },
  ], now);
  expect(new Date(first).getDay()).toBe(1);
  expect(result.length).toBe(52 * 7 + 3);
  expect(result[0]).toEqual({ day: first, week: 0, weekday: 0, tokens: 21, requests: 1, cost: 0.02, partial: false });
  expect(result[1]?.tokens).toBe(0);
  expect(result[1]?.partial).toBe(false);
  expect(result.at(-1)).toEqual({ day: new Date(2026, 11, 2).getTime(), week: 52, weekday: 2, tokens: 24, requests: 2, cost: null, partial: true });
});

test("summary slices local dates including today and keeps missing prices distinct from zero", () => {
  const now = new Date(2026, 10, 2, 0, 1).getTime();
  const row = (back: number, tokens: number, costUsd: number | null) => ({
    day: 0, start: new Date(2026, 10, 2 - back).getTime(), turns: 1, tokens, costUsd, pricedTurns: costUsd === null ? 0 : 1,
  });
  const days = historyDays([row(0, 8, null), row(6, 4, 0.04), row(7, 2, 0.01), row(29, 1, 1), row(30, 16, 2)], now);
  expect(periodTotal(days, 1)).toEqual({ tokens: 8, requests: 1, cost: null, partial: true });
  expect(periodTotal(days, 7)).toEqual({ tokens: 12, requests: 2, cost: 0.04, partial: true });
  expect(periodTotal(days, 30)).toEqual({ tokens: 15, requests: 4, cost: 1.05, partial: true });
  expect(periodTotal(historyDays([], now), 1)).toEqual({ tokens: 0, requests: 0, cost: 0, partial: false });
});

test("heatmap includes the current local date at midnight", () => {
  const now = new Date(2026, 11, 7, 0, 15).getTime();
  const first = historyStart(now);
  const result = historyDays([], now);
  expect(new Date(first).getDay()).toBe(1);
  expect(result.length).toBe(52 * 7 + 1);
  expect(result.at(-1)?.day).toBe(new Date(2026, 11, 7).getTime());
});

test("trend starts align to local hours and keep distinct instants across DST", () => {
  const now = new Date(2026, 10, 1, 4, 15).getTime();
  const since = now - 10 * 3_600_000;
  const hours = trendStarts(since, now, true);
  expect(hours[0]! <= since).toBe(true);
  expect(hours.at(-1)).toBe(new Date(2026, 10, 1, 4).getTime());
  expect(hours.every((hour, index) => new Date(hour).getMinutes() === 0 && (index === 0 || (hour - hours[index - 1]!) === 3_600_000))).toBe(true);
  const day = new Date(2026, 9, 31).getTime();
  expect(trendStarts(day, now, false)).toEqual([day, new Date(2026, 10, 1).getTime()]);
});

test("heatmap levels use quartiles of positive days only", () => {
  const quartiles = heatQuartiles([0, 0, 49, 4, 100, 17]);
  expect(quartiles).toEqual([4, 17, 49]);
  expect([0, 4, 17, 49, 100].map((value) => heatLevel(value, quartiles))).toEqual([0, 1, 2, 3, 4]);
});

test("compact numbers use consistent significant figures across en and zh-CN", () => {
  expect([0, 42, 999, 1000, 1250, 42_000, 65_600, 200_000, 999_600, 31_460_000, 78_510_000, 454_480_000, 740_540_000, 999_600_000, 1_000_000_000, 1_570_000_000, 9_892_000_000]
    .map((n) => compactNumber(n, "en"))).toEqual([
    "0", "42", "999", "1K", "1.25K", "42K", "65.6K", "200K", "1M", "31.5M", "78.5M", "454M", "741M", "1B", "1B", "1.57B", "9.89B",
  ]);
  expect([0, 6420, 10_000, 42_000, 65_600, 200_000, 1_234_000, 78_510_000, 99_996_000, 392_530_000, 740_540_000, 1_000_000_000, 1_716_000_000, 5_650_000_000, 9_892_000_000]
    .map((n) => compactNumber(n, "zh-CN"))).toEqual([
    "0", "6,420", "1 万", "4.2 万", "6.56 万", "20 万", "123 万", "7851 万", "1 亿", "3.93 亿", "7.41 亿", "10 亿", "17.2 亿", "56.5 亿", "98.9 亿",
  ]);
});

test("cost, percent, speed, and reset formatting follow uniform rules", () => {
  expect(formatCost(null, false, "en")).toBe("—");
  expect(formatCost(0, false, "en")).toBe("$0.00");
  expect(formatCost(0.004, false, "en")).toBe("<$0.01");
  expect(formatCost(1793.21, false, "en")).toBe("$1,793.21");
  expect(formatCost(1793.21, true, "en")).toBe("$1,793.21+");
  expect([0, 0.005, 0.5, 5, 12.5, 500, 1500, 10_000].map(axisCost)).toEqual([
    "$0", "$0.005", "$0.50", "$5", "$12.50", "$500", "$1.5K", "$10K",
  ]);
  expect([0, 0.0004, 0.042, 0.57, 0.738, 0.9999, 1].map((n) => percent(n, "en"))).toEqual([
    "0%", "<0.1%", "4.2%", "57.0%", "73.8%", "100%", "100%",
  ]);
  expect([null, 0, 4.26, 9.96, 83.2, 1240].map((n) => formatSpeed(n, "en"))).toEqual([
    "—", "—", "4.3 tok/s", "10 tok/s", "83 tok/s", "1,240 tok/s",
  ]);
  expect(resetsIn(120 * 60_000, 0)).toBe("Resets in 2h");
  expect(resetsIn(135 * 60_000, 0)).toBe("Resets in 2h 15m");
});
