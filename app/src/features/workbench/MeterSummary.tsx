import { computed, locale, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { report as reportResult } from "../../shared/feedback";
import { agentOf, isOnline } from "../../store/session";
import type { ContextReportView, ThreadView } from "../../store/types";
import { drainLevel, fillLevel, GaugeRing, StackedBar, Swatch, type BarSegment, type GaugeLevel } from "../../ui/ContextBar";
import { Icon } from "../../ui/Icon";
import { isNarrow } from "../../ui/layout";
import type { Tone } from "../../ui/styles";
import { HintPanel, Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { refreshUsageLimits } from "../../store/workbench";
import { formatSpeed, resetsIn, windowPeriod, windowScope, type LimitRow } from "../usage/usage";
import { compactReady, compactSupported, compactThread } from "./compact";
import { autoCompactOf, contextReport, freeSpace, kindLabel, orderedSlices, sectionOf, toneOf, type ContextTone } from "./context";
import { SummaryBody, SummaryDivider, SummaryIcon, SummaryItem } from "./DetailsParts";
import { contextShare, limitLeft, meterLimits, meterSpeed } from "./meter";

const SHOWN_KINDS = 5;
const LIMIT_REFRESH_MS = 60_000;

export function percentText(share: number, digits = 0): string {
  return new Intl.NumberFormat(locale(), { style: "percent", minimumFractionDigits: digits, maximumFractionDigits: digits }).format(share);
}

function tokensText(value: number): string {
  return new Intl.NumberFormat(locale(), { notation: "compact", maximumFractionDigits: 1 }).format(value);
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
  const ordered = computed(() => orderedSlices(props.report.slices));
  const used = computed(() => ordered().filter(slice => sectionOf(slice.kind) === "used").sort((a, b) => b.tokens - a.tokens));
  const shown = () => used().slice(0, SHOWN_KINDS);
  const rest = () => used().slice(SHOWN_KINDS).reduce((sum, slice) => sum + slice.tokens, 0);
  const reserved = () => ordered().find((slice) => slice.kind === "autocompactBuffer");
  const segments = (): BarSegment[] => {
    const measured = used();
    const { used: usedTokens, window } = props.report;
    const total = measured.reduce((sum, slice) => sum + slice.tokens, 0);
    const scale = total > usedTokens ? usedTokens / total : 1;
    return [
      ...measured.map((slice) => ({ key: slice.kind, tone: toneOf(slice.kind), share: slice.tokens * scale / window })),
      { key: "unattributed", tone: "muted", share: Math.max(0, usedTokens - total) / window },
      ...ordered().filter((slice) => sectionOf(slice.kind) === "reserve" && slice.kind !== "freeSpace").map((slice) => ({
        key: slice.kind, tone: toneOf(slice.kind), share: slice.tokens / window,
      })),
    ];
  };
  return (
    <View class="w-full pb-1" testID="context-breakdown">
      <View class="w-full px-2 pb-1.5 pt-1">
        <StackedBar segments={segments()} testID="context-segments" />
      </View>
      <Each of={shown()} key={(slice) => slice.kind}>
        {(slice) => <UsageRow tone={toneOf(slice().kind)} label={kindLabel(slice().kind)} tokens={slice().tokens} testID={`context-slice-${slice().kind}`} />}
      </Each>
      <If when={rest() > 0}>
        <UsageRow tone="muted" label={t("context.kind.other")} tokens={rest()} testID="context-slice-rest" />
      </If>
      <If when={reserved()}>
        {(slice) => <UsageRow tone={toneOf(slice().kind)} label={kindLabel(slice().kind)} tokens={slice().tokens} testID="context-slice-reserved" muted />}
      </If>
      <UsageRow tone="free" label={t("context.kind.freeSpace")} tokens={freeSpace(props.report)} testID="context-slice-free" muted />
    </View>
  );
}

function limitKey(row: LimitRow) {
  return [row.kind, row.durationMinutes, row.scope, row.budget?.id].filter(Boolean).join("-");
}

const valueTones: Record<GaugeLevel, Tone> = { base: "2", warning: "warning", destructive: "destructive" };

function MeterRow(props: {
  testID: string; label: string; share: number | null; level: GaugeLevel; value: string; tone?: Tone; detail?: string; tooltip?: JSX.Element;
}) {
  return (
    <View testID={props.testID} class="h-7 w-full flex-row items-center gap-[9px] px-2" tooltip={props.tooltip}
      accessibilityLabel={[props.label, props.detail, props.value].filter(Boolean).join(" · ")}>
      <GaugeRing share={props.share} level={props.level} />
      <Txt grow lines={1}>{props.label}</Txt>
      <If when={props.detail}>{(detail) => <Txt size="small" tone="4" lines={1} shrink tabular>{detail()}</Txt>}</If>
      <Txt size="small" tone={props.tone ?? (props.share === null ? "4" : valueTones[props.level])} lines={1} tabular>{props.value}</Txt>
    </View>
  );
}

function ContextRow(props: { thread: ThreadView }) {
  const report = () => contextReport(props.thread);
  const itemized = () => {
    const known = report();
    return known && known.window > 0 && known.slices.length > 0 ? known : undefined;
  };
  const share = () => contextShare(props.thread);
  const ratio = () => {
    const known = report();
    return known && known.window > 0 ? t("context.ratio", { used: tokensText(known.used), max: tokensText(known.window) }) : undefined;
  };
  const amount = () => {
    const known = report();
    return known && known.window <= 0 ? t("context.tokensUsed", { used: tokensText(known.used) }) : undefined;
  };
  const breakdown = () => {
    const shown = itemized();
    if (!shown) return report() ? undefined : <Tip label={t("tools.noContext")} placement="left" />;
    return isNarrow() ? undefined : <HintPanel size="small"><ContextBreakdown report={shown} /></HintPanel>;
  };
  return (
    <>
      <MeterRow testID="meter-context" label={t("details.context")} share={share()} level={fillLevel(share())} detail={ratio()}
        tone={amount() ? "2" : undefined} value={amount() ?? (share() === null ? "—" : percentText(share() ?? 0))} tooltip={breakdown()} />
      <If when={isNarrow() ? itemized() : undefined}>{(shown) => <ContextBreakdown report={shown()} />}</If>
    </>
  );
}

function limitName(row: LimitRow) {
  const period = windowPeriod(row, true);
  return [windowScope(row.scope), row.kind === "budget" ? period : t("tools.limitName", { window: period })].filter(Boolean).join(" · ");
}

function LimitLine(props: { row: LimitRow; now: number }) {
  const left = () => limitLeft(props.row);
  const level = () => drainLevel(left());
  const reset = () => props.row.resetsAt == null ? undefined : resetsIn(props.row.resetsAt, props.now);
  return (
    <MeterRow testID={`meter-limit-${limitKey(props.row)}`} label={limitName(props.row)} share={left()} level={level()}
      detail={isNarrow() || level() !== "base" ? reset() : undefined}
      value={left() === null ? t("usage.limits.expired") : t("usage.remaining", { value: Math.round((left() ?? 0) * 100) })}
      tooltip={reset() ? <Tip label={reset() ?? ""} placement="left" /> : undefined} />
  );
}

function SpeedRow(props: { thread: ThreadView }) {
  const speed = () => meterSpeed(props.thread);
  return (
    <MeterRow testID="meter-speed" label={t("usage.speed")} level="base"
      share={speed() ? (speed()?.last ?? 0) / (speed()?.peak || 1) : null} value={formatSpeed(speed()?.last ?? null)}
      tooltip={<Tip placement="left" label={speed() ? t("tools.averageSpeed", { rate: formatSpeed(speed()?.average ?? null) }) : t("tools.noSpeed")} />} />
  );
}

function CompactRow(props: { thread: ThreadView }) {
  const automatic = () => {
    const setting = agentOf(props.thread.agentId, props.thread.envId)?.capabilities.autoCompact
      ? autoCompactOf(contextReport(props.thread)) : undefined;
    if (!setting) return undefined;
    return setting.on ? t("tools.autoCompactsAt", { percent: percentText(setting.share) }) : t("tools.autoCompactOff");
  };
  return (
    <If when={compactSupported(props.thread)}>
      <SummaryDivider />
      <SummaryItem label={t("context.compact")} testID="context-compact" disabled={!compactReady(props.thread)}
        onPress={() => reportResult(compactThread(props.thread))}>
        <SummaryIcon><Icon name="collapse-all" size={14} tone="3" hoverTone="1" /></SummaryIcon>
        <Txt grow lines={1}>{t("tools.compact")}</Txt>
        <If when={automatic()}>{(text) => <Txt size="small" tone="4" lines={1} tabular>{text()}</Txt>}</If>
      </SummaryItem>
    </If>
  );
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
  return (
    <SummaryBody testID="context-summary">
      <ContextRow thread={props.thread} />
      <Each of={limits()} key={limitKey}>{(row) => <LimitLine row={row()} now={now()} />}</Each>
      <SpeedRow thread={props.thread} />
      <CompactRow thread={props.thread} />
    </SummaryBody>
  );
}
