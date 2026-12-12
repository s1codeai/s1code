import { View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import type { AgentView, LimitsView } from "../../store/types";
import { LevelBar } from "../../ui/ContextBar";
import { Icon } from "../../ui/Icon";
import { hoverWidth } from "../../ui/layout";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { compactNumber, formatSpeed, limitRows, resetsIn, windowLabel, type Speed } from "./usage";

function limitTone(used: number): "warning" | "destructive" | undefined {
  if (used > 90) return "destructive";
  if (used > 80) return "warning";
  return undefined;
}

export function LimitMeters(props: { limits: LimitsView | null | undefined; now: number; testID?: string }) {
  return (
    <Each of={limitRows(props.limits, props.now)} key={(row) => row.kind}>
      {(row) => (
        <View class="w-full gap-1" testID={props.testID ? `${props.testID}-${row().kind}` : undefined}>
          <View class="flex-row items-baseline gap-2">
            <Txt size="small" tone="2" grow>{windowLabel(row().kind)}</Txt>
            <Txt size="small" tone={limitTone(row().used) ?? "1"} tabular>
              {t("usage.percentUsed", { used: row().used })}
            </Txt>
          </View>
          <LevelBar status share={row().used / 100} />
          <If when={row().resetsAt !== null}>
            <Txt size="small" tone="3" tabular>{resetsIn(row().resetsAt ?? 0, props.now)}</Txt>
          </If>
        </View>
      )}
    </Each>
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
            <Each of={limits()} key={(row) => row.kind}>
              {(row) => (
                <View class="min-w-0 shrink flex-row items-center gap-1" testID={`usage-card-limit-${row().kind}`}>
                  <Txt size="small" tone="3" lines={1} shrink>{row().kind === "fiveHour" ? t("usage.window.shortFiveHour") : windowLabel(row().kind)}</Txt>
                  <Txt size="small" tone={limitTone(row().used) ?? "2"} lines={1} tabular>{t("usage.percentUsed", { used: row().used })}</Txt>
                </View>
              )}
            </Each>
            <View class="flex-1" />
            <Icon name="chevron-right" size={12} tone="4" />
          </View>
        </Pressable>
      </If>
    </View>
  );
}
