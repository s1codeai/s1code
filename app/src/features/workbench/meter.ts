import { t } from "nsh/i18n";
import { agentOf, threadKey } from "../../store/session";
import { configuredModel, displayModelName, modelOf } from "../../store/models";
import { currentThread, currentTurns } from "../../store/selection";
import type { ThreadView, TurnView } from "../../store/types";
import { formatSpeed, modelLimitRows, modelSpeed, type LimitRow, type ModelRef, type Speed } from "../usage/usage";
import { contextReport } from "./context";

export function selectedModel(thread: ThreadView): ModelRef | undefined {
  const agent = agentOf(thread.agentId, thread.envId);
  const id = thread.modelId || (agent ? configuredModel(agent, "") : "");
  if (!id) return undefined;
  const model = modelOf(agent, id);
  return { modelId: id, name: model ? displayModelName(model) : id };
}

export function meterTitle(thread: ThreadView): string {
  return selectedModel(thread)?.name ?? t("tools.meter");
}

function threadTurns(thread: ThreadView): TurnView[] {
  const current = currentThread();
  return current && threadKey(current) === threadKey(thread) ? currentTurns() : [];
}

export function contextShare(thread: ThreadView): number | null {
  const report = contextReport(thread);
  return report && report.window > 0 ? Math.min(1, report.used / report.window) : null;
}

export function meterLimits(thread: ThreadView, now = Date.now()): LimitRow[] {
  const agent = agentOf(thread.agentId, thread.envId);
  const models = (agent?.models ?? []).map((model) => ({ modelId: model.modelId, name: model.name }));
  return modelLimitRows(agent?.limits, now, models, selectedModel(thread));
}

export function tightestLimit(rows: LimitRow[]): LimitRow | undefined {
  return rows.reduce<LimitRow | undefined>((tight, row) => {
    if (row.used === null) return tight;
    return !tight || row.used > (tight.used ?? 0) ? row : tight;
  }, undefined);
}

export function limitLeft(row: LimitRow | undefined): number | null {
  return row?.used == null ? null : Math.max(0, 100 - row.used) / 100;
}

export function meterSpeed(thread: ThreadView): Speed | null {
  return modelSpeed(threadTurns(thread), selectedModel(thread));
}

function speedNote(thread: ThreadView): string | undefined {
  const speed = meterSpeed(thread);
  return speed ? formatSpeed(speed.last) : undefined;
}

export function meterNote(thread: ThreadView, percent: (share: number) => string): string | undefined {
  const context = contextShare(thread);
  const left = limitLeft(tightestLimit(meterLimits(thread)));
  const parts = [
    context === null ? undefined : t("tools.contextUsed", { percent: percent(context) }),
    left === null ? undefined : t("usage.remaining", { value: Math.round(left * 100) }),
    speedNote(thread),
  ].filter((part): part is string => part !== undefined);
  return parts.length ? parts.join(" · ") : undefined;
}
