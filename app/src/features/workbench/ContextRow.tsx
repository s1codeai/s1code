import { locale, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Chevron, layoutNext } from "../../ui/motion";
import { task } from "../../lib/reactive";
import { agentOf } from "../../store/session";
import { agentSettings, saveAgentSettings } from "../../store/settings";
import type { ThreadView, ContextReportView, ContextSliceView } from "../../store/types";
import { Button } from "../../ui/Button";
import { MeterBar, StackedBar, Swatch, type BarSegment } from "../../ui/ContextBar";
import { Pressable } from "../../ui/Pressable";
import { Switch } from "../../ui/Switch";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { persist, report } from "../../shared/feedback";
import { contextExpanded, toggleContextExpanded } from "../../shared/layout";
import { compactReady, compactSupported, compactThread } from "./compact";
import { contextOf, kindLabel, orderedSlices, sectionOf, toneOf, type ContextSection } from "./context";
import { Divider, SectionHeader } from "./DetailsParts";

function percentText(share: number, digits = 0): string {
  return new Intl.NumberFormat(locale(), { style: "percent", minimumFractionDigits: digits, maximumFractionDigits: digits }).format(share);
}

function tokensText(value: number): string {
  return new Intl.NumberFormat(locale(), { notation: "compact", maximumFractionDigits: 1 }).format(value);
}

function SliceRow(props: { slice: ContextSliceView; window: number }) {
  const deferred = () => sectionOf(props.slice.kind) === "deferred";
  return (
    <View class="h-7 w-full flex-row items-center gap-2.5 px-2.5" testID={`context-slice-${props.slice.kind}`}>
      <Swatch tone={toneOf(props.slice.kind)} />
      <Txt tone="2" lines={1} grow>
        {kindLabel(props.slice.kind)}
      </Txt>
      <Txt size="small" tone="3" tabular>
        {tokensText(props.slice.tokens)}
      </Txt>
      <View class="w-12 shrink-0 items-end">
        <If when={!deferred()} else={<Txt size="small" tone="4">{t("context.notCounted")}</Txt>}>
          <Txt size="small" tone="2" tabular>
            {percentText(props.slice.tokens / props.window, 1)}
          </Txt>
        </If>
      </View>
    </View>
  );
}

function DetailList(props: { label: string; count: number; testID: string; items: { key: string; label: string; tokens: number }[] }) {
  const open = signal(false);
  return (
    <If when={props.count > 0}>
      <Pressable shape="row" label={props.label} testID={props.testID} expanded={open()} onPress={() => { layoutNext(); open.update((value) => !value); }}>
        <View class="h-7 w-full flex-row items-center gap-2.5 px-2.5">
          <Chevron open={open()} small tone="4" />
          <Txt tone="2" hoverTone="1" lines={1} grow>
            {props.label}
          </Txt>
          <Txt size="small" tone="3" tabular>
            {props.count}
          </Txt>
        </View>
      </Pressable>
      <If when={open()}>
        <Each of={props.items} key={(item) => item.key}>
          {(item) => (
            <View class="h-6 w-full flex-row items-center gap-2 pl-8 pr-2.5" tooltip={<Tip label={item().label} placement="left" />}>
              <Txt size="small" tone="3" lines={1} grow>
                {item().label}
              </Txt>
              <Txt size="small" tone="4" tabular>
                {tokensText(item().tokens)}
              </Txt>
            </View>
          )}
        </Each>
      </If>
    </If>
  );
}

function ContextBreakdown(props: { report: ContextReportView }) {
  const slices = () => orderedSlices(props.report.slices);
  const section = (name: ContextSection) => slices().filter((slice) => sectionOf(slice.kind) === name);
  const segments = (): BarSegment[] => {
    const { used, window } = props.report;
    const measured = section("used");
    const total = measured.reduce((sum, slice) => sum + slice.tokens, 0);
    const scale = total > used ? used / total : 1;
    return [
      ...measured.map((slice) => ({ key: slice.kind, tone: toneOf(slice.kind), share: slice.tokens * scale / window })),
      { key: "unattributed", tone: "muted", share: Math.max(0, used - total) / window },
      ...section("reserve").filter((slice) => slice.kind !== "freeSpace").map((slice) => ({
        key: slice.kind, tone: toneOf(slice.kind), share: slice.tokens / window,
      })),
    ];
  };
  return (
    <View class="w-full pb-1" testID="context-breakdown">
      <View class="w-full flex-row items-center gap-2 px-2.5 pb-2 pt-0.5">
        <Txt tone="1" grow>
          {t("context.usedShort", { used: Math.round((props.report.used / props.report.window) * 100) })}
        </Txt>
        <Txt size="small" tone="3" tabular>
          {t("context.ratio", { used: tokensText(props.report.used), max: tokensText(props.report.window) })}
        </Txt>
      </View>
      <View class="w-full px-2.5 pb-2">
        <StackedBar segments={segments()} testID="context-bar" />
      </View>
      <Each of={section("used")} key={(slice) => slice.kind}>
        {(slice) => <SliceRow slice={slice()} window={props.report.window} />}
      </Each>
      <If when={section("reserve").length > 0}>
        <View class="h-2" />
        <Each of={section("reserve")} key={(slice) => slice.kind}>
          {(slice) => <SliceRow slice={slice()} window={props.report.window} />}
        </Each>
      </If>
      <If when={section("deferred").length > 0}>
        <View class="h-2" />
        <Each of={section("deferred")} key={(slice) => slice.kind}>
          {(slice) => <SliceRow slice={slice()} window={props.report.window} />}
        </Each>
      </If>
      <DetailList
        label={t("context.kind.mcpTools")}
        count={props.report.mcpTools.length}
        testID="context-mcp-tools"
        items={props.report.mcpTools.map((tool) => ({ key: tool.name, label: tool.name, tokens: tool.tokens }))}
      />
      <DetailList
        label={t("context.kind.memoryFiles")}
        count={props.report.memoryFiles.length}
        testID="context-memory-files"
        items={props.report.memoryFiles.map((file) => ({ key: file.path, label: file.path, tokens: file.tokens }))}
      />
    </View>
  );
}

function CompactControls(props: { thread: ThreadView }) {
  const agent = () => agentOf(props.thread.agentId, props.thread.envId);
  const name = () => agent()?.name ?? props.thread.agentId;
  const auto = () => agentSettings(props.thread.agentId, props.thread.envId).autoCompact;
  const compact = task(async () => {
    const result = await compactThread(props.thread);
    if (!result.ok) report(result);
  });
  return (
    <View class="w-full pb-1" testID="context-compact">
      <If when={compactSupported(props.thread)}>
        <View class="min-h-9 w-full flex-row items-center gap-2.5 px-2.5 py-1">
          <View class="min-w-0 flex-1">
            <Txt tone="2" lines={1}>
              {t("context.compact")}
            </Txt>
            <Txt size="small" tone="4">
              {props.thread.busy ? t("context.compactBusy") : t("context.compactHint")}
            </Txt>
          </View>
          <Button
            testID="context-compact-now"
            label={t("context.compactNow")}
            variant="outline"
            busy={compact.busy()}
            disabled={compact.busy() || !compactReady(props.thread)}
            onPress={() => void compact()}
          />
        </View>
      </If>
      <View class="min-h-9 w-full flex-row items-center gap-2.5 px-2.5 py-1">
        <View class="min-w-0 flex-1">
          <Txt tone="2" lines={1}>
            {t("context.autoCompact")}
          </Txt>
          <Txt size="small" tone="4">
            {agent()?.capabilities.autoCompact ? t("context.autoCompactHint", { agent: name() }) : t("context.autoCompactManaged", { agent: name() })}
          </Txt>
        </View>
        <If when={agent()?.capabilities.autoCompact}>
          <Switch
            testID="context-auto-compact"
            label={t("context.autoCompact")}
            checked={auto()}
            onChange={(checked) => persist(saveAgentSettings(props.thread.agentId, { autoCompact: checked }, props.thread.envId))}
          />
        </If>
      </View>
    </View>
  );
}

export function ContextRow(props: { thread: ThreadView }) {
  const gauge = () => contextOf(props.thread);
  return (
    <If when={gauge()}>
      {(value) => {
        const share = () => Math.min(1, value().used / value().window);
        const report = () => value().report;
        const canExpand = () => (report()?.slices.length ?? 0) > 0 || agentOf(props.thread.agentId, props.thread.envId) !== undefined;
        const open = () => canExpand() && contextExpanded();
        return (
          <View class="w-full" testID="details-context">
            <Divider />
            <SectionHeader
              icon="usage"
              label={t("details.context")}
              accessibilityLabel={t("details.context")}
              testID="details-context-toggle"
              open={open()}
              chevron={canExpand()}
              disabled={!canExpand()}
              onToggle={toggleContextExpanded}
            >
              <If when={!open()}>
                <Txt size="small" tone="3" tabular>
                  {percentText(share())}
                </Txt>
                <MeterBar share={share()} />
              </If>
            </SectionHeader>
            <If when={open()}>
              <CompactControls thread={props.thread} />
              <If when={report()?.slices.length ? report() : null}>
                {(full) => (
                  <>
                    <View class="mx-2.5 mb-2 h-px bg-line-1" />
                    <ContextBreakdown report={full()} />
                  </>
                )}
              </If>
            </If>
          </View>
        );
      }}
    </If>
  );
}
