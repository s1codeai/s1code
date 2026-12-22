import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import type { AgentView } from "../../store/types";
import { UsageDial, UsageShare } from "../../ui/UsageCharts";
import { isWide } from "../../ui/layout";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { joinDots } from "../../i18n/format";
import { limitGroups, resetsIn, tightestLimit, usageHue, windowLabel, windowPeriod, windowScope, type LimitRow } from "./usage";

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

export function TightestLimit(props: { agent: AgentView; now: number; testID: string }) {
  const row = computed(() => tightestLimit(props.agent.limits, props.now));
  return (
    <If when={row()}>
      {(limit) => {
        const spent = () => limit().used >= 100;
        const resetsAt = () => limit().resetsAt;
        const text = () => {
          const at = resetsAt();
          if (spent()) return at == null ? t("settings.agents.spent") : joinDots([t("settings.agents.spent"), resetsIn(at, props.now)]);
          return joinDots([t("usage.remaining", { value: 100 - limit().used }), windowPeriod(limit(), true)]);
        };
        return (
          <View testID={props.testID} class="mr-1.5 flex-row items-center gap-2">
            <If when={isWide() && !spent()}>
              <View class="w-13"><UsageShare hue={usageHue(props.agent.agentId, props.agent.kind)} share={(100 - limit().used) / 100} /></View>
            </If>
            <View classList={{ "min-w-[108px]": isWide() && !spent() }}>
              <Txt size="small" tone={limitTone(limit().used) ?? "3"} lines={1} tabular>{text()}</Txt>
            </View>
          </View>
        );
      }}
    </If>
  );
}
