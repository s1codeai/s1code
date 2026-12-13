import { View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import type { AgentView } from "../../store/types";
import { UsageShare } from "../../ui/UsageCharts";
import { Icon } from "../../ui/Icon";
import { hoverWidth, isWide } from "../../ui/layout";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { compactNumber, formatSpeed, limitRows, resetsIn, usageHue, windowLabel, type LimitRow, type Speed } from "./usage";

function limitTone(used: number): "warning" | "destructive" | undefined {
  if (used > 90) return "destructive";
  if (used > 80) return "warning";
  return undefined;
}

function limitKey(row: LimitRow) {
  return row.scope ? `${row.kind}-${row.scope}` : row.kind;
}

export function LimitMeters(props: { compact?: boolean; agent: AgentView; now: number; testID: string }) {
  const label = (row: LimitRow) => row.kind === "monthly" && props.agent.kind === "claude"
    ? t("usage.window.spend") : windowLabel(row);
  const reset = (row: LimitRow) => row.resetsAt === null ? undefined : resetsIn(row.resetsAt, props.now);
  const bar = (row: LimitRow) => (
    <UsageShare hue={usageHue(props.agent.agentId, props.agent.kind)} share={1 - (row.used ?? 0) / 100} limit={!props.compact} />
  );
  const value = (row: LimitRow) => (
    <If when={row.used !== null} else={<Txt size="small" tone="warning">{t("usage.limits.expired")}</Txt>}>
      <Txt size={props.compact ? "small" : "heading"} weight="semibold" tone={limitTone(row.used ?? 0) ?? "1"} tabular lines={1}>
        {props.compact ? t("usage.summary.percent", { value: 100 - (row.used ?? 0) }) : t("usage.remaining", { value: 100 - (row.used ?? 0) })}
      </Txt>
    </If>
  );
  return (
    <View class="gap-3" classList={{ "flex-row flex-wrap gap-x-5": props.compact }}>
      <Each of={limitRows(props.agent.limits, props.now)} key={limitKey}>
        {(row) => (
          <View class="gap-1.5" classList={{ "min-w-[180px] flex-1 justify-end": props.compact }}
            testID={`${props.testID}-${limitKey(row())}`}
            tooltip={props.compact ? <Tip label={label(row())} detail={reset(row())} /> : undefined}>
            <If when={props.compact} else={
              <View class="min-h-9 flex-row items-center gap-3">
                <View classList={{ "w-[212px] shrink-0": isWide(), "min-w-0 flex-1": !isWide() }}>
                  <Txt weight="medium">{label(row())}</Txt>
                  <If when={reset(row())}>{(text) => <Txt size="small" tone="3" tabular>{text()}</Txt>}</If>
                </View>
                <If when={isWide()}><View class="min-w-0 flex-1"><If when={row().used !== null}>{bar(row())}</If></View></If>
                <View class="min-w-[88px] items-end">{value(row())}</View>
              </View>
            }>
              <View class="flex-row items-baseline gap-2">
                <Txt size="small" tone="2" grow>{label(row())}</Txt>
                {value(row())}
              </View>
            </If>
            <If when={(props.compact || !isWide()) && row().used !== null}>{bar(row())}</If>
          </View>
        )}
      </Each>
    </View>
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
                <View class="min-w-0 shrink flex-row items-center gap-1" testID={`usage-card-limit-${row().kind}`}>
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
