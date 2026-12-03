import { Canvas, locale, token, View } from "nsh";
import { t } from "nsh/i18n";
import { currentTurns, type TurnView } from "../../store/client";
import { Tip } from "../../ui/Tip";
import { scopedTestId, ThreadScopeContext } from "../thread/scope";

export type ContextUsage = { used: number; max: number | null };

export function contextUsage(turns: TurnView[] = currentTurns()): ContextUsage | null {
  const turn = turns.findLast((candidate) => candidate.contextTokens != null && candidate.contextTokens > 0);
  if (turn?.contextTokens == null) return null;
  return { used: turn.contextTokens, max: turn.contextWindow != null && turn.contextWindow > 0 ? turn.contextWindow : null };
}

function percent(usage: ContextUsage): number | null {
  if (usage.max === null) return null;
  return Math.round(Math.max(0, Math.min(100, (usage.used / usage.max) * 100)));
}

function compact(value: number): string {
  return new Intl.NumberFormat(locale(), { notation: "compact", maximumFractionDigits: 1 }).format(value);
}

function color(name: string): string {
  return token(name as never) as unknown as string;
}

function Ring(props: { usage: ContextUsage }) {
  const share = () => percent(props.usage);
  const stroke = () => {
    const value = share() ?? 0;
    if (value >= 90) return color("destructive");
    if (value >= 80) return color("warning");
    return color("fg-2");
  };
  return (
    <Canvas
      class="size-3.5"
      draw={(cx, size) => {
        const center = size.width / 2;
        const radius = center - 1.5;
        cx.lineWidth = 2;
        cx.strokeStyle = color("line-2");
        cx.beginPath();
        cx.arc(center, center, radius, 0, Math.PI * 2);
        cx.stroke();
        const value = share();
        if (value === null || value <= 0) return;
        cx.strokeStyle = stroke();
        cx.lineCap = "round";
        cx.beginPath();
        cx.arc(center, center, radius, -Math.PI / 2, -Math.PI / 2 + (Math.PI * 2 * Math.max(value, 3)) / 100);
        cx.stroke();
      }}
    />
  );
}

export function ContextRing() {
  const scope = ThreadScopeContext();
  return (
    <If when={contextUsage(scope.turns())}>
      {(usage) => {
        const share = () => percent(usage());
        const label = () => (share() === null ? t("context.tokensUsed", { used: compact(usage().used) }) : t("context.percentUsed", { used: share() ?? 0 }));
        const detail = () => {
          const max = usage().max;
          return max === null ? undefined : t("context.ofTokens", { used: compact(usage().used), max: compact(max) });
        };
        return (
          <View
            testID={scopedTestId(scope, "context-ring")}
            accessibilityLabel={label()}
            class="size-6 items-center justify-center rounded-full"
            tooltip={<Tip label={label()} detail={detail()} placement="top" />}
          >
            <Ring usage={usage()} />
          </View>
        );
      }}
    </If>
  );
}
