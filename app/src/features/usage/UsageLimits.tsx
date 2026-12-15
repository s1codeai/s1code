import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { environmentName } from "../../shared/names";
import type { AgentView, EnvironmentView } from "../../store/types";
import { AgentLogo } from "../../ui/AgentLogo";
import { isWide } from "../../ui/layout";
import { SettingBlock, SettingCard, SettingRow } from "../../ui/Setting";
import { SkeletonIcon, SkeletonTxt } from "../../ui/Skeleton";
import { Txt } from "../../ui/Txt";
import { UsageDial, UsageShare } from "../../ui/UsageCharts";
import { checkedLabel, providerPlan } from "../settings/providers/status";
import { LimitMeters } from "./LimitMeters";

const STALE_AFTER_MS = 30_000;
const OFFLINE_STALE_AFTER_MS = 180_000;

export type LimitsAccount = { env: EnvironmentView; agent: AgentView; offline?: boolean };

const accountFrame = (windows: number) =>
  ({ flexGrow: windows, flexBasis: Math.max(142, Math.min(4, windows) * 60 + 18) });

function LimitsCard(props: { compact?: boolean; agent: AgentView; machine?: EnvironmentView; offline?: boolean; now: number }) {
  const updated = () => props.agent.limits?.updatedAt ?? 0;
  const stale = () => props.offline
    ? props.now - updated() > OFFLINE_STALE_AFTER_MS
    : (props.agent.checkedAt ?? 0) - updated() > STALE_AFTER_MS;
  const checkedAt = () => props.agent.limits && checkedLabel(updated(), props.now);
  const plan = () => (props.compact && stale() ? checkedAt() : undefined) ?? providerPlan(props.agent, props.compact);
  const id = () => props.machine ? `${props.machine.envId}-${props.agent.agentId}` : props.agent.agentId;
  const identity = () => (
    <View class="min-w-0 gap-0.5" classList={{ "items-center": props.compact }}>
      <View class="flex-row items-center gap-2">
        <AgentLogo kind={props.agent.kind} size={16} />
        <Txt size="title" weight="semibold" shrink lines={1}>{props.agent.name}</Txt>
        <If when={!props.compact && isWide() && plan()}>
          {(name) => <Txt size="small" tone="3" shrink lines={1}>{name()}</Txt>}
        </If>
      </View>
      <If when={(props.compact || !isWide()) && plan()}>
        {(name) => <Txt size="small" tone={props.compact && stale() ? "warning" : "3"} lines={1}>{name()}</Txt>}
      </If>
      <If when={props.machine}>
        {(env) => <Txt size="small" tone="3" lines={1}>{environmentName(env())}</Txt>}
      </If>
    </View>
  );
  const meters = () => <LimitMeters compact={props.compact} agent={props.agent} now={props.now} testID={`usage-limit-${id()}`} />;
  return (
    <If when={props.compact} else={
      <SettingCard raised testID={`usage-limits-${id()}`}>
        <SettingBlock>
          <View class="gap-3 px-1 py-1">
            <View class="flex-row items-center justify-between gap-2">
              <View class="min-w-0 flex-1">{identity()}</View>
              <If when={checkedAt()}>{(label) => <Txt size="kbd" tone={stale() ? "warning" : "3"} tabular>{label()}</Txt>}</If>
            </View>
            {meters()}
          </View>
        </SettingBlock>
      </SettingCard>
    }>
      <View testID={`usage-summary-limits-${id()}`} class="gap-3 border-l border-t border-line-1 px-2 py-3.5"
        style={accountFrame(props.agent.limits?.windows.length ?? 0)}>
        {identity()}
        {meters()}
      </View>
    </If>
  );
}

function CompactSkeleton() {
  return (
    <View testID="usage-limits-loading" class="-ml-px flex-row flex-wrap">
      <Each of={[3, 2]}>
        {(windows) => (
          <View class="gap-3 border-l border-t border-line-1 px-2 py-3.5" style={accountFrame(windows())}>
            <View class="items-center gap-0.5">
              <View class="flex-row items-center gap-2"><SkeletonIcon /><SkeletonTxt loading bar="w-20" size="title" /></View>
              <SkeletonTxt loading bar="w-14" size="small" />
            </View>
            <View class="items-center gap-1">
              <View class="w-full flex-row">
                <Each of={Array.from({ length: windows() }, (_, index) => index)}>
                  {() => (
                    <View class="min-w-[58px] flex-1 items-center gap-1">
                      <UsageDial hue="other" remaining={0} text="" />
                      <SkeletonTxt loading bar="w-8" size="small" />
                    </View>
                  )}
                </Each>
              </View>
              <SkeletonTxt loading bar="w-14" size="kbd" />
            </View>
          </View>
        )}
      </Each>
    </View>
  );
}

function CardSkeleton() {
  return (
    <SettingCard raised testID="usage-limits-loading">
      <SettingBlock>
        <View class="gap-3 px-1 py-1">
          <View class="flex-row items-center gap-2">
            <SkeletonIcon />
            <View class="min-w-0 flex-1"><SkeletonTxt loading bar="w-28" size="title" /></View>
            <SkeletonTxt loading bar="w-20" size="kbd" />
          </View>
          <Each of={[0, 1]}>
            {() => (
              <View class="min-h-9 flex-row items-center gap-3">
                <View classList={{ "w-[212px] shrink-0": isWide(), "min-w-0 flex-1": !isWide() }}>
                  <SkeletonTxt loading bar="w-16" />
                  <SkeletonTxt loading bar="w-28" size="small" />
                </View>
                <If when={isWide()}><View class="min-w-0 flex-1"><UsageShare hue="other" share={0} limit /></View></If>
                <View class="min-w-[88px] items-end"><SkeletonTxt loading bar="w-16" size="heading" /></View>
              </View>
            )}
          </Each>
        </View>
      </SettingBlock>
    </SettingCard>
  );
}

export function UsageLimits(props: {
  accounts: LimitsAccount[];
  everyMachine?: boolean;
  loading?: boolean;
  offline?: boolean;
  now: number;
  compact?: boolean;
}) {
  const reported = computed(() => props.accounts.filter(({ agent }) =>
    agent.enabled && agent.kind !== "fake" && agent.limits?.windows.length));
  const empty = () => props.offline ? t("usage.offline") : t("usage.limits.empty");
  const cards = () => (
    <Each of={reported()} key={({ env, agent }) => JSON.stringify([env.envId, agent.agentId])}>
      {(row) => <LimitsCard compact={props.compact} agent={row().agent} machine={props.everyMachine ? row().env : undefined} offline={row().offline} now={props.now} />}
    </Each>
  );
  return (
    <If when={reported().length} else={
      <If when={props.loading} else={
        <If when={props.compact} else={<SettingCard raised><SettingRow title={empty()} /></SettingCard>}><SettingRow title={empty()} /></If>
      }>
        <If when={props.compact} else={<CardSkeleton />}><CompactSkeleton /></If>
      </If>
    }>
      <If when={props.compact} else={cards()}>
        <View class="-ml-px flex-row flex-wrap">{cards()}</View>
      </If>
    </If>
  );
}
