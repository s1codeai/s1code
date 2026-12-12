import { View, type JSX, type ViewRef } from "nsh";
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

function Section(props: { label: string; value?: string; tone?: "warning" | "destructive"; testID: string; buttonRef?: (button: ViewRef) => void; onPress: () => void; children?: JSX.Element }) {
  return (
    <Pressable shape="row" label={props.label} testID={props.testID} buttonRef={props.buttonRef} onPress={props.onPress}>
      <View class="w-full gap-1.5 px-2.5 py-2">
        <View class="flex-row items-center gap-2">
          <Txt size="small" weight="medium" grow>{props.label}</Txt>
          <If when={props.value}>
            <Txt size="small" tone={props.tone ?? "2"} tabular>{props.value}</Txt>
          </If>
          <Icon name="chevron-right" size={12} tone="4" />
        </View>
        {props.children}
      </View>
    </Pressable>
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
  const share = () => (props.max ? props.used / props.max : null);
  return (
    <View class="p-1.5" style={{ width: hoverWidth(252) }} testID="usage-card">
      <Section
        testID="usage-card-context"
        buttonRef={props.contextRef}
        label={t("usage.context")}
        value={share() === null ? t("usage.tokenCount", { count: compactNumber(props.used) }) : t("usage.percentUsed", { used: Math.round((share() ?? 0) * 100) })}
        tone={limitTone((share() ?? 0) * 100)}
        onPress={props.onContext}
      >
        <If when={props.max}>
          <LevelBar status share={share() ?? 0} />
          <Txt size="small" tone="3" tabular>
            {t("context.ofTokens", { used: compactNumber(props.used), max: compactNumber(props.max ?? 0) })}
          </Txt>
        </If>
      </Section>
      <If when={(props.agent?.limits?.windows.length ?? 0) > 0}>
        <View class="mx-2.5 my-0.5 h-px bg-line-1" />
        <Section testID="usage-card-limits" label={t("usage.group.limits")} onPress={props.onLimits}>
          <LimitMeters limits={props.agent?.limits} now={props.now} testID="usage-card-limit" />
        </Section>
      </If>
      <If when={props.speed}>
        {(speed) => (
          <>
            <View class="mx-2.5 my-0.5 h-px bg-line-1" />
            <Section
              testID="usage-card-speed"
              label={t("usage.speed")}
              value={formatSpeed(speed().last)}
              onPress={props.onSpeed}
            />
          </>
        )}
      </If>
    </View>
  );
}
