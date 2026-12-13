import { computed, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import type { AgentView } from "../../store/types";
import { UsageDial, UsageShare } from "../../ui/UsageCharts";
import { Icon } from "../../ui/Icon";
import { hoverWidth, isWide } from "../../ui/layout";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { compactNumber, formatSpeed, limitGroups, limitRows, resetsIn, usageHue, windowLabel, windowPeriod, windowScope, type LimitRow, type Speed } from "./usage";

function limitTone(used: number): "warning" | "destructive" | undefined {
  if (used > 90) return "destructive";
  if (used > 80) return "warning";
  return undefined;
}

function limitKey(row: LimitRow) {
  return [row.kind, row.durationMinutes, row.scope, row.budget?.id].filter(Boolean).join("-");
}

type MeterProps = { compact?: boolean; agent: AgentView; now: number; testID: string };

function LimitReading(props: MeterProps & { row: LimitRow }) {
  const remaining = () => props.row.used === null ? null : 100 - (props.row.used ?? 0);
  const spend = () => props.row.kind === "monthly" && props.agent.kind === "claude";
  const label = () => spend() ? t("usage.window.spend") : windowLabel(props.row);
  const period = () => spend() ? label() : windowPeriod(props.row, true);
  const reset = () => props.row.resetsAt === null ? undefined : resetsIn(props.row.resetsAt ?? 0, props.now);
  const status = () => remaining() === null ? t("usage.limits.expired") : t("usage.remaining", { value: remaining() ?? 0 });
  const title = () => [label(), status()].join(" · ");
  const hue = () => usageHue(props.agent.agentId, props.agent.kind);
  const bar = () => <UsageShare hue={hue()} share={(remaining() ?? 0) / 100} limit />;
  return (
    <View testID={`${props.testID}-${limitKey(props.row)}`} accessibilityLabel={[title(), reset()].filter(Boolean).join(" · ")}
      tooltip={props.compact ? <Tip label={title()} detail={reset()} placement="top" /> : undefined}
      classList={{ "min-w-[58px] flex-1 items-center gap-1": props.compact, "gap-1.5": !props.compact }}>
      <If when={props.compact} else={
        <>
          <View class="min-h-9 flex-row items-center gap-3">
            <View classList={{ "w-[212px] shrink-0": isWide(), "min-w-0 flex-1": !isWide() }}>
              <Txt weight="medium">{label()}</Txt>
              <If when={reset()}>{(text) => <Txt size="small" tone="3" tabular>{text()}</Txt>}</If>
            </View>
            <If when={isWide()}><View class="min-w-0 flex-1"><If when={remaining() !== null}>{bar()}</If></View></If>
            <View class="min-w-[88px] items-end">
              <Txt size={remaining() === null ? "small" : "heading"} weight="semibold" tabular
                tone={remaining() === null ? "warning" : limitTone(props.row.used ?? 0) ?? "1"}>{status()}</Txt>
            </View>
          </View>
          <If when={!isWide() && remaining() !== null}>{bar()}</If>
        </>
      }>
        <UsageDial hue={hue()} remaining={remaining()} tone={limitTone(props.row.used ?? 0)}
          text={remaining() === null ? "—" : t("usage.summary.percent", { value: remaining() ?? 0 })} />
        <Txt size="small" tone="2" weight="medium">{period()}</Txt>
      </If>
    </View>
  );
}

export function LimitMeters(props: MeterProps) {
  const groups = computed(() => limitGroups(props.agent.limits, props.now));
  const groupLabel = (scope: string | null) => {
    if (scope === null && props.agent.kind === "opencode") return t("usage.budget.all");
    if (scope === null && props.agent.kind === "claude" && groups().some((group) => group.scope)) return t("usage.allModels");
    return windowScope(scope);
  };
  const meters = (rows: () => LimitRow[]) => (
    <Each of={rows()} key={limitKey}>
      {(row) => <LimitReading row={row()} agent={props.agent} now={props.now} testID={props.testID} compact={props.compact} />}
    </Each>
  );
  return (
    <If when={props.compact} else={
      <View class="gap-3">{meters(() => groups().flatMap((group) => group.windows))}</View>
    }>
      <View class="flex-row flex-wrap items-start gap-y-3">
        <Each of={groups()} key={(group) => group.scope ?? ""}>
          {(group) => (
            <View class="items-center gap-1" style={{ flexGrow: group().windows.length, flexBasis: 58 * Math.min(2, group().windows.length) }}>
              <View class="w-full flex-row flex-wrap gap-y-2">{meters(() => group().windows)}</View>
              <If when={groupLabel(group().scope)}>
                {(scope) => <Txt size="kbd" tone="3" lines={2}>{scope()}</Txt>}
              </If>
            </View>
          )}
        </Each>
      </View>
    </If>
  );
}

export function UsageCard(props: {
  agent?: AgentView;
  used: number;
  max: number | null;
  speed: Speed | null;
  now: number;
  contextRef?: (button: ViewRef) => void;
  onContext: () => void;
  onLimits: () => void;
  onSpeed: () => void;
}) {
  const share = () => props.max ? Math.round(props.used / props.max * 100) : null;
  const context = () => {
    const used = share();
    return used === null ? t("usage.tokenCount", { count: compactNumber(props.used) }) : t("usage.percentUsed", { used });
  };
  const tokens = () => t("context.ofTokens", { used: compactNumber(props.used), max: compactNumber(props.max ?? 0) });
  const limits = () => limitRows(props.agent?.limits, props.now);
  const compact = () => limits().filter((row) => !row.scope && row.used !== null).slice(0, 2);
  return (
    <View class="p-1" style={{ width: hoverWidth(limits().length || props.speed ? 312 : 220) }} testID="usage-card">
      <View class="flex-row items-center gap-1">
        <View class="min-w-0 flex-1">
          <Pressable shape="row" label={t("usage.context")} testID="usage-card-context" buttonRef={props.contextRef} onPress={props.onContext}>
            <View class="flex-row items-center gap-1.5 px-1.5 py-1">
              <Txt size="small" weight="medium" grow lines={1}>{t("usage.context")}</Txt>
              <Txt size="small" tone={limitTone(share() ?? 0) ?? "2"} tabular lines={1} shrink>{context()}</Txt>
              <Icon name="chevron-right" size={12} tone="4" />
            </View>
            <If when={props.max && !limits().length}>
              <View class="px-1.5 pb-1"><Txt size="small" tone="3" tabular lines={1}>{tokens()}</Txt></View>
            </If>
          </Pressable>
        </View>
        <If when={props.speed}>
          {(speed) => (
            <View class="min-w-0 max-w-[42%] shrink">
              <Pressable shape="row" label={t("usage.speed")} testID="usage-card-speed" onPress={props.onSpeed}>
                <View class="flex-row items-center gap-1 px-1.5 py-1">
                  <Txt size="small" tone="2" tabular lines={1} shrink>{formatSpeed(speed().last)}</Txt>
                  <Icon name="chevron-right" size={12} tone="4" />
                </View>
              </Pressable>
            </View>
          )}
        </If>
      </View>
      <If when={limits().length > 0}>
        <Pressable shape="row" label={t("usage.group.limits")} testID="usage-card-limits" onPress={props.onLimits}>
          <View class="flex-row items-center gap-2 px-1.5 py-1">
            <Each of={compact()} key={limitKey}>
              {(row) => (
                <View class="min-w-0 shrink flex-row items-center gap-1" testID={`usage-card-limit-${limitKey(row())}`}>
                  <Txt size="small" tone="3" lines={1} shrink>{windowLabel(row(), true)}</Txt>
                  <Txt size="small" tone={limitTone(row().used ?? 0) ?? "2"} lines={1} tabular>{t("usage.percentUsed", { used: row().used ?? 0 })}</Txt>
                </View>
              )}
            </Each>
            <If when={!compact().length} else={
              <If when={limits().length > compact().length}>
                <Txt size="small" tone="3" lines={1}>{t("usage.limits.more", { count: limits().length - compact().length })}</Txt>
              </If>
            }>
              <Txt size="small" tone="2" lines={1}>{t("usage.group.limits")}</Txt>
            </If>
            <View class="flex-1" />
            <Icon name="chevron-right" size={12} tone="4" />
          </View>
        </Pressable>
      </If>
    </View>
  );
}
