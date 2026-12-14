import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { reportAsync } from "../../shared/feedback";
import { agentOf, isOnline } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { refreshUsageLimits } from "../../store/workbench";
import { Txt } from "../../ui/Txt";
import { LimitMeters } from "../usage/LimitMeters";
import { limitRows } from "../usage/usage";
import { SummaryBody, SummaryLine } from "./DetailsParts";

const limitedAgent = (thread: ThreadView) => {
  const agent = agentOf(thread.agentId, thread.envId);
  return agent?.limits?.windows.length ? agent : undefined;
};

export function limitsNote(thread: ThreadView): string | undefined {
  const used = limitRows(limitedAgent(thread)?.limits, Date.now())
    .map((row) => row.used)
    .filter((value): value is number => value !== null);
  return used.length ? t("usage.remaining", { value: 100 - Math.max(...used) }) : undefined;
}

export function LimitsSummary(props: { thread: ThreadView }) {
  const now = signal(Date.now());
  const tick = pending();
  watch(() => isOnline(props.thread.envId) ? props.thread.envId : null, (envId) => {
    if (!envId) return;
    const read = () => void reportAsync(refreshUsageLimits(envId, false)).finally(() => now.set(Date.now()));
    read();
    tick.every(60_000, read);
    return () => tick.cancel();
  });
  return (
    <SummaryBody testID="limits-summary">
      <If when={limitedAgent(props.thread)} else={
        <SummaryLine><Txt size="small" tone="3" lines={2}>{t("tools.noLimits")}</Txt></SummaryLine>
      }>
        {(agent) => <View class="px-2 pb-2 pt-1"><LimitMeters compact agent={agent()} now={now()} testID="tools-limit" /></View>}
      </If>
    </SummaryBody>
  );
}
