import { Canvas, token, View } from "nsh";
import { t } from "nsh/i18n";
import { contextUsage, type ContextUsage } from "../workbench/context";
import { agents, openThread } from "../../store/client";
import { HoverCard } from "../../ui/HoverCard";
import { UsageCard } from "../usage/UsageCard";
import { compactNumber, speedOf } from "../usage/usage";
import { openUsageSettings, revealContext } from "../shell/state";
import { scopedTestId, ThreadScopeContext } from "../thread/scope";

function percent(usage: ContextUsage): number | null {
  if (usage.max === null) return null;
  return Math.round(Math.max(0, Math.min(100, (usage.used / usage.max) * 100)));
}

function color(name: string): string {
  return token(name as never) as unknown as string;
}

function Ring(props: { usage: ContextUsage }) {
  const share = () => percent(props.usage);
  const stroke = () => {
    const value = props.usage.max ? (props.usage.used / props.usage.max) * 100 : 0;
    if (value > 90) return color("destructive");
    if (value > 80) return color("warning");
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
  const usage = () => contextUsage(scope.turns(), scope.threadId());
  const label = () => {
    const current = usage();
    const share = current ? percent(current) : null;
    return share === null ? t("context.tokensUsed", { used: compactNumber(current?.used ?? 0) }) : t("context.percentUsed", { used: share });
  };
  const agent = () => agents().find((entry) => entry.agentId === scope.thread()?.agentId);
  function showContext() {
    const thread = scope.thread();
    if (scope.role === "side" && thread) openThread(thread.threadId, thread.envId);
    revealContext();
  }
  return (
    <If when={usage() !== null}>
      <HoverCard
        label={label()}
        testID={scopedTestId(scope, "context-ring")}
        cardID={scopedTestId(scope, "usage-tip")}
        trigger={
          <View class="size-6 items-center justify-center">
            <Ring usage={usage() ?? { used: 0, max: null }} />
          </View>
        }
      >
        {(close, first) => (
          <UsageCard
            contextRef={first}
            agent={agent()}
            used={usage()?.used ?? 0}
            max={usage()?.max ?? null}
            speed={speedOf(scope.turns())}
            now={Date.now()}
            onContext={() => { close(); showContext(); }}
            onLimits={() => { close(); openUsageSettings("limits"); }}
            onSpeed={() => { close(); openUsageSettings("tokens"); }}
          />
        )}
      </HoverCard>
    </If>
  );
}
