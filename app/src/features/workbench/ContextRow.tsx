import { locale, View } from "nsh";
import { t } from "nsh/i18n";
import { reportAsync } from "../../shared/feedback";
import type { ContextReportView, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { MeterBar, StackedBar, Swatch, type BarSegment } from "../../ui/ContextBar";
import { Txt } from "../../ui/Txt";
import { compactReady, compactSupported, compactThread } from "./compact";
import { contextOf, contextUsage, kindLabel, orderedSlices, sectionOf, toneOf, type ContextTone } from "./context";
import { SummaryBody, SummaryFooter } from "./DetailsParts";

const SHOWN_KINDS = 3;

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

export function ContextRow(props: { thread: ThreadView }) {
  const gauge = () => contextOf(props.thread);
  const usage = () => contextUsage();
  return (
    <View class="w-full" testID="context-summary">
      <If when={gauge()?.report} else={
        <View class="gap-2 px-2 pb-2">
          <If when={usage()} else={<Txt size="small" tone="3">{t("tools.noContext")}</Txt>}>
            {(value) => (
              <View class="flex-row items-center gap-2">
                <Txt size="small" tone="2" grow tabular>
                  {value().max ? t("context.ofTokens", { used: tokensText(value().used), max: tokensText(value().max ?? 0) })
                    : t("context.tokensUsed", { used: tokensText(value().used) })}
                </Txt>
                <If when={value().max}>
                  {(max) => <MeterBar share={value().used / max()} />}
                </If>
              </View>
            )}
          </If>
        </View>
      }>
        {(report) => <ContextBreakdown report={report()} />}
      </If>
    </View>
  );
}

function autoCompactText(thread: ThreadView) {
  const report = contextOf(thread)?.report;
  const buffer = report?.slices.find((slice) => slice.kind === "autocompactBuffer")?.tokens ?? 0;
  if (!report || buffer <= 0) return undefined;
  return t("tools.autoCompactsAt", { percent: percentText((report.window - buffer) / report.window) });
}

export function ContextSummary(props: { thread: ThreadView }) {
  return (
    <>
      <SummaryBody><ContextRow thread={props.thread} /></SummaryBody>
      <If when={compactSupported(props.thread) || autoCompactText(props.thread)}>
        <SummaryFooter>
          <Txt size="small" tone="3" grow lines={1}>{autoCompactText(props.thread) ?? ""}</Txt>
          <If when={compactSupported(props.thread)}>
            <Button size="small" variant="outline" label={t("tools.compact")} disabled={!compactReady(props.thread)} testID="context-compact"
              onPress={() => reportAsync(compactThread(props.thread))} />
          </If>
        </SummaryFooter>
      </If>
    </>
  );
}
