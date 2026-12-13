import { View } from "nsh";
import { t } from "nsh/i18n";
import { UsageRing } from "../../ui/ContextBar";
import { contextUsage, contextPercent } from "../workbench/context";
import { agentOf } from "../../store/session";
import { openThread } from "../../store/selection";
import { InteractiveHoverCard } from "../../ui/InteractiveHoverCard";
import { UsageCard } from "../usage/UsageCard";
import { compactNumber, speedOf } from "../usage/usage";
import { openUsageSettings } from "../../shared/dialogs";
import { revealContext } from "../workbench/tools";
import { scopedTestId, ThreadScopeContext } from "../thread/scope";

export function ContextRing(props: { lift: () => number }) {
  const scope = ThreadScopeContext();
  const usage = () => contextUsage(scope.turns(), scope.thread());
  const label = () => {
    const current = usage();
    const share = contextPercent(current);
    return share === null ? t("context.tokensUsed", { used: compactNumber(current?.used ?? 0) }) : t("context.percentUsed", { used: share });
  };
  const agent = () => {
    const thread = scope.thread();
    return thread && agentOf(thread.agentId, thread.envId);
  };
  function openThreadUsage(section: "limits" | "tokens") {
    openUsageSettings(section, scope.thread()?.envId);
  }
  function showContext() {
    const thread = scope.thread();
    if (scope.role === "side" && thread) openThread(thread.threadId, thread.envId);
    revealContext();
  }
  return (
    <If when={usage() !== null}>
      <InteractiveHoverCard
        hoverCorridor
        label={label()}
        testID={scopedTestId(scope, "context-ring")}
        cardID={scopedTestId(scope, "usage-tip")}
        offset={props.lift()}
        trigger={
          <View class="size-6 items-center justify-center">
            <UsageRing percent={contextPercent(usage())} identity={scope.threadId()} />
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
