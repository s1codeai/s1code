import { locale, View } from "nsh";
import { t } from "nsh/i18n";
import { currentThread, currentTurns, type TurnView } from "../../store/client";
import { Txt } from "../../ui/Txt";
import { contextUsage } from "../composer/ContextRing";
import { agentName } from "../shell/names";

function latestTurn(): TurnView | undefined {
  return currentTurns().findLast((turn) => turn.contextTokens != null && turn.contextTokens > 0);
}

function percent(used: number, max: number | null): number | null {
  if (max === null || max <= 0) return null;
  return Math.round(Math.max(0, Math.min(100, (used / max) * 100)));
}

function compact(value: number): string {
  return new Intl.NumberFormat(locale(), { notation: "compact", maximumFractionDigits: 1 }).format(value);
}

function Row(props: { label: string; value: string; testID?: string }) {
  return (
    <View class="min-h-[30px] flex-row items-baseline gap-2 border-b border-line-1 py-1">
      <Txt size="small" tone="3" shrink>
        {props.label}
      </Txt>
      <View class="flex-1" />
      <Txt size="small" tone="2" tabular testID={props.testID}>
        {props.value}
      </Txt>
    </View>
  );
}

export function ContextPanel() {
  const usage = () => contextUsage();
  const startedAt = () => {
    const value = latestTurn()?.startedAt;
    return value != null ? new Date(value).toLocaleTimeString(locale()) : "—";
  };
  const agent = () => {
    const id = currentThread()?.agentId;
    return id ? agentName(id) : "—";
  };
  const share = () => {
    const current = usage();
    return current ? percent(current.used, current.max) : null;
  };
  return (
    <View testID="context-panel" class="w-full p-3">
      <If
        when={usage()}
        else={
          <Txt tone="3" size="small">
            {t("context.empty")}
          </Txt>
        }
      >
        {(current) => (
          <View class="w-full gap-3">
            <View class="gap-1">
              <View class="flex-row items-baseline gap-2">
                <Txt tone="3" size="small" grow>
                  {t("context.window")}
                </Txt>
                <Txt tone="2" size="small" tabular testID="context-readout">
                  {current().max === null
                    ? t("context.tokensUsed", { used: compact(current().used) })
                    : t("context.ofTokens", { used: compact(current().used), max: compact(current().max ?? 0) })}
                </Txt>
              </View>
              <View class="mt-1 h-1.5 w-full overflow-hidden rounded-full bg-surface-2">
                <View
                  class="h-full rounded-full bg-fg-2"
                  style={{ width: `${Math.max(share() ?? 0, 2)}%` }}
                  classList={{ "bg-warning": (share() ?? 0) >= 80 && (share() ?? 0) < 90, "bg-destructive": (share() ?? 0) >= 90 }}
                />
              </View>
            </View>
            <View class="w-full">
              <Row label={t("context.turns")} value={String(currentTurns().length)} testID="context-turns" />
              <Row label={t("context.turnStarted")} value={startedAt()} />
              <Row label={t("context.agent")} value={agent()} />
              <Row
                label={t("context.mode")}
                value={currentThread()?.interactionMode === "plan" ? t("context.planMode") : t("context.defaultMode")}
              />
            </View>
            <View class="gap-1">
              <Txt tone="3" size="small">
                {t("context.detail")}
              </Txt>
              <Txt tone="4" size="small">
                {t("context.detailBody")}
              </Txt>
            </View>
          </View>
        )}
      </If>
    </View>
  );
}
