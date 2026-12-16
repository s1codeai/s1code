import { locale, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { report as reportResult } from "../../shared/feedback";
import { isOnline } from "../../store/session";
import type { ContextReportView, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { drainLevel, fillLevel, GaugeArc, StackedBar, Swatch, type BarSegment, type GaugeLevel } from "../../ui/ContextBar";
import type { Tone } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { refreshUsageLimits } from "../../store/workbench";
import { formatSpeed, resetsIn, speedRate, windowLabel, windowPeriod, windowScope, type LimitRow } from "../usage/usage";
import { compactReady, compactSupported, compactThread } from "./compact";
import { contextOf, contextUsage, kindLabel, orderedSlices, sectionOf, toneOf, type ContextTone } from "./context";
import { SummaryBody, SummaryDivider, SummaryFooter } from "./DetailsParts";
import { contextShare, limitLeft, meterLimits, meterSpeed, tightestLimit } from "./meter";

const SHOWN_KINDS = 3;
const LIMIT_REFRESH_MS = 60_000;

export function percentText(share: number, digits = 0): string {
  return new Intl.NumberFormat(locale(), { style: "percent", minimumFractionDigits: digits, maximumFractionDigits: digits }).format(share);
}

function tokensText(value: number): string {
  return new Intl.NumberFormat(locale(), { notation: "compact", maximumFractionDigits: 1 }).format(value);
}

export function contextNote(thread: ThreadView): string | undefined {
  const report = contextOf(thread)?.report;
  const usage = report ? { used: report.used, max: report.window } : contextUsage();
  if (!usage) return undefined;
  if (!usage.max) return t("context.tokensUsed", { used: tokensText(usage.used) });
  return [t("context.ratio", { used: tokensText(usage.used), max: tokensText(usage.max) }), percentText(usage.used / usage.max)].join(" · ");
}

const levelTones: Record<GaugeLevel, Tone> = { base: "1", warning: "warning", destructive: "destructive" };

function Gauge(props: {
  testID: string; share: number | null; level: GaugeLevel; value: string; unit: string; caption: string;
  tip: string; detail?: string;
}) {
  return (
    <View testID={props.testID} class="min-w-0 flex-1 items-center gap-1"
      accessibilityLabel={[props.caption, props.tip, props.detail].filter(Boolean).join(" · ")}
      tooltip={<Tip label={props.tip} detail={props.detail} placement="top" />}>
      <View class="relative size-[62px] items-center justify-center">
        <GaugeArc share={props.share} level={props.level} base="fg-2" thickness={5} />
        <Txt size="title" weight="semibold" tone={props.share === null ? "3" : levelTones[props.level]} tabular>{props.value}</Txt>
        <Txt size="kbd" tone="3" lines={1}>{props.unit}</Txt>
      </View>
      <Txt size="small" tone="2" lines={1}>{props.caption}</Txt>
    </View>
  );
}

function ContextGauge(props: { thread: ThreadView }) {
  const share = () => contextShare(props.thread);
  const usage = () => contextOf(props.thread);
  return (
    <Gauge testID="meter-context" share={share()} level={fillLevel(share())}
      value={share() === null ? "—" : percentText(share() ?? 0)} unit={t("tools.used")} caption={t("details.context")}
      tip={usage() ? t("context.ofTokens", { used: tokensText(usage()?.used ?? 0), max: tokensText(usage()?.window ?? 0) }) : t("tools.noContext")} />
  );
}

function LimitGauge(props: { thread: ThreadView; row: LimitRow; now: number }) {
  const left = () => limitLeft(props.row);
  return (
    <Gauge testID="meter-limit" share={left()} level={drainLevel(left())}
      value={left() === null ? "—" : percentText(left() ?? 0)} unit={t("tools.left")}
      caption={shortLabel(props.row)}
      tip={[windowLabel(props.row), left() === null ? t("usage.limits.expired") : t("usage.remaining", { value: Math.round((left() ?? 0) * 100) })].join(" · ")}
      detail={props.row.resetsAt == null ? undefined : resetsIn(props.row.resetsAt, props.now)} />
  );
}

function SpeedGauge(props: { thread: ThreadView }) {
  const speed = () => meterSpeed(props.thread);
  return (
    <Gauge testID="meter-speed" share={speed() ? (speed()?.last ?? 0) / (speed()?.peak || 1) : null} level="base"
      value={speed() ? speedRate(speed()?.last ?? 0) : "—"} unit={t("tools.tokPerSecond")} caption={t("usage.speed")}
      tip={speed() ? t("tools.lastSpeed", { rate: formatSpeed(speed()?.last ?? null) }) : t("tools.noSpeed")}
      detail={speed() ? t("tools.averageSpeed", { rate: formatSpeed(speed()?.average ?? null) }) : undefined} />
  );
}

function UsageRow(props: { tone: ContextTone; label: string; tokens: number; testID: string; muted?: boolean }) {
  return (
    <View class="h-7 w-full flex-row items-center gap-2.5 px-2" testID={props.testID}>
      <Swatch tone={props.tone} />
      <Txt tone={props.muted ? "3" : "2"} lines={1} grow>{props.label}</Txt>
      <Txt size="small" tone="3" tabular>{tokensText(props.tokens)}</Txt>
    </View>
  );
}

function ContextBreakdown(props: { report: ContextReportView }) {
  const used = () => orderedSlices(props.report.slices).filter((slice) => sectionOf(slice.kind) === "used").sort((a, b) => b.tokens - a.tokens);
  const shown = () => used().slice(0, SHOWN_KINDS);
  const rest = () => used().slice(SHOWN_KINDS).reduce((sum, slice) => sum + slice.tokens, 0);
  const free = () => Math.max(0, props.report.window - props.report.used);
  const segments = (): BarSegment[] => {
    const measured = used();
    const { used: usedTokens, window } = props.report;
    const total = measured.reduce((sum, slice) => sum + slice.tokens, 0);
    const scale = total > usedTokens ? usedTokens / total : 1;
    return [
      ...measured.map((slice) => ({ key: slice.kind, tone: toneOf(slice.kind), share: slice.tokens * scale / window })),
      { key: "unattributed", tone: "muted", share: Math.max(0, usedTokens - total) / window },
      ...orderedSlices(props.report.slices).filter((slice) => sectionOf(slice.kind) === "reserve" && slice.kind !== "freeSpace").map((slice) => ({
        key: slice.kind, tone: toneOf(slice.kind), share: slice.tokens / window,
      })),
    ];
  };
  return (
    <View class="w-full pb-1" testID="context-breakdown">
      <View class="w-full px-2 pb-1.5 pt-1">
        <StackedBar segments={segments()} testID="context-bar" />
      </View>
      <Each of={shown()} key={(slice) => slice.kind}>
        {(slice) => <UsageRow tone={toneOf(slice().kind)} label={kindLabel(slice().kind)} tokens={slice().tokens} testID={`context-slice-${slice().kind}`} />}
      </Each>
      <If when={rest() > 0}>
        <UsageRow tone="muted" label={t("context.kind.other")} tokens={rest()} testID="context-slice-rest" />
      </If>
      <UsageRow tone="free" label={t("context.kind.freeSpace")} tokens={free()} testID="context-slice-free" muted />
    </View>
  );
}

function shortLabel(row: LimitRow) {
  return [windowScope(row.scope), windowPeriod(row, true)].filter(Boolean).join(" · ");
}

function limitKey(row: LimitRow) {
  return [row.kind, row.durationMinutes, row.scope, row.budget?.id].filter(Boolean).join("-");
}

const lineTones: Record<GaugeLevel, Tone> = { base: "3", warning: "warning", destructive: "destructive" };

function LimitLine(props: { row: LimitRow; now: number }) {
  const left = () => limitLeft(props.row);
  return (
    <View class="h-7 w-full flex-row items-center gap-2 px-2" testID={`meter-limit-${limitKey(props.row)}`}>
      <Txt tone="2" lines={1} shrink>{shortLabel(props.row)}</Txt>
      <View class="min-w-0 flex-1">
        <If when={props.row.resetsAt != null}>
          <Txt size="small" tone="4" lines={1} tabular>{resetsIn(props.row.resetsAt ?? 0, props.now)}</Txt>
        </If>
      </View>
      <Txt size="small" tabular tone={left() === null ? "warning" : lineTones[drainLevel(left())]}>
        {left() === null ? t("usage.limits.expired") : t("usage.remaining", { value: Math.round((left() ?? 0) * 100) })}
      </Txt>
    </View>
  );
}

function autoCompactText(thread: ThreadView) {
  const report = contextOf(thread)?.report;
  const buffer = report?.slices.find((slice) => slice.kind === "autocompactBuffer")?.tokens ?? 0;
  if (!report || buffer <= 0) return undefined;
  return t("tools.autoCompactsAt", { percent: percentText((report.window - buffer) / report.window) });
}

function quietLimits(thread: ThreadView, now: (at: number) => void) {
  const tick = pending();
  watch(() => isOnline(thread.envId) ? thread.envId : null, (envId) => {
    if (!envId) return;
    const read = () => void refreshUsageLimits(envId, false).catch(() => undefined).finally(() => now(Date.now()));
    read();
    tick.every(LIMIT_REFRESH_MS, read);
    return () => tick.cancel();
  });
}

export function MeterSummary(props: { thread: ThreadView }) {
  const now = signal(Date.now());
  quietLimits(props.thread, now.set);
  const limits = () => meterLimits(props.thread, now());
  const tight = () => tightestLimit(limits());
  return (
    <>
      <SummaryBody testID="context-summary">
        <View testID="meter-gauges" class="w-full flex-row items-start px-1 pb-2.5 pt-1.5">
          <ContextGauge thread={props.thread} />
          <If when={tight()}>{(row) => <LimitGauge thread={props.thread} row={row()} now={now()} />}</If>
          <SpeedGauge thread={props.thread} />
        </View>
        <If when={contextOf(props.thread)?.report}>
          {(report) => <ContextBreakdown report={report()} />}
        </If>
        <If when={limits().length > 0}>
          <SummaryDivider />
          <View testID="meter-limits" class="w-full pb-1">
            <Each of={limits()} key={limitKey}>{(row) => <LimitLine row={row()} now={now()} />}</Each>
          </View>
        </If>
      </SummaryBody>
      <If when={compactSupported(props.thread) || autoCompactText(props.thread)}>
        <SummaryFooter>
          <Txt size="small" tone="3" grow lines={1}>{autoCompactText(props.thread) ?? ""}</Txt>
          <If when={compactSupported(props.thread)}>
            <Button size="small" variant="outline" label={t("tools.compact")} disabled={!compactReady(props.thread)} testID="context-compact"
              onPress={() => reportResult(compactThread(props.thread))} />
          </If>
        </SummaryFooter>
      </If>
    </>
  );
}
