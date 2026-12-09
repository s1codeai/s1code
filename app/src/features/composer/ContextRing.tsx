import { Canvas, token, View } from "nsh";
import { t } from "nsh/i18n";
import { clamp } from "../../lib/collections";
import { contextUsage, type ContextUsage } from "../workbench/context";
import { agentOf } from "../../store/session";
import { openThread } from "../../store/selection";
import { InteractiveHoverCard } from "../../ui/InteractiveHoverCard";
import { UsageCard } from "../usage/UsageCard";
import { compactNumber, speedOf } from "../usage/usage";
import { openUsageSettings } from "../../shared/dialogs";
import { setSettingsTarget } from "../environments/target";
import { revealContext } from "../../shared/layout";
import { scopedTestId, ThreadScopeContext } from "../thread/scope";

function percent(usage: ContextUsage): number | null {
  if (usage.max === null) return null;
  return Math.round(clamp((usage.used / usage.max) * 100, 0, 100));
}

function Ring(props: { usage: ContextUsage }) {
  const share = () => percent(props.usage);
  const fill = () => {
    const value = props.usage.max ? (props.usage.used / props.usage.max) * 100 : 0;
    if (value > 90) return token("destructive");
    if (value > 80) return token("warning");
    return token("fg-2");
  };
  return (
    <Canvas
      class="size-3.5"
      draw={(cx, size) => {
        const center = size.width / 2;
        const radius = center - 0.75;
        if (radius <= 2) return;
        cx.lineWidth = 1.25;
        cx.strokeStyle = token("fg-4");
        cx.beginPath();
        cx.arc(center, center, radius, 0, Math.PI * 2);
        cx.stroke();
        const value = share();
        if (value === null || value <= 0) return;
        cx.fillStyle = fill();
        cx.beginPath();
        cx.moveTo(center, center);
        cx.arc(center, center, radius - 2, -Math.PI / 2, -Math.PI / 2 + (Math.PI * 2 * Math.max(value, 6)) / 100);
        cx.closePath();
        cx.fill();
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
  const agent = () => {
    const thread = scope.thread();
    return thread && agentOf(thread.agentId, thread.envId);
  };
  function openThreadUsage(section: "limits" | "tokens") {
    const thread = scope.thread();
    if (thread) setSettingsTarget(thread.envId);
    openUsageSettings(section);
  }
  function showContext() {
    const thread = scope.thread();
    if (scope.role === "side" && thread) openThread(thread.threadId, thread.envId);
    revealContext();
  }
  return (
    <If when={usage() !== null}>
      <InteractiveHoverCard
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
            onLimits={() => { close(); openThreadUsage("limits"); }}
            onSpeed={() => { close(); openThreadUsage("tokens"); }}
          />
        )}
      </InteractiveHoverCard>
    </If>
  );
}
