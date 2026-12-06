import { effect, signal, untracked } from "nsh";
import { currentThread, currentTurns } from "../../store/selection";
import type { ThreadView, TurnView, ContextKind, ContextReportView, ContextSliceView } from "../../store/types";
import { threadContext } from "../../store/workbench";

export type ContextTone = "chart1" | "chart2" | "chart3" | "chart4" | "muted" | "buffer" | "free";
export type ContextSection = "used" | "reserve" | "deferred";

export type ContextGauge = { used: number; window: number; report: ContextReportView | null };

export type ContextUsage = { used: number; max: number | null };

const reports = signal<Map<string, ContextReportView>>(new Map());

const keyOf = (thread: ThreadView) => thread.threadId;

export function contextUsage(turns: TurnView[] = currentTurns(), threadId: string | null = currentThread()?.threadId ?? null): ContextUsage | null {
  const report = threadId ? reports().get(threadId) : undefined;
  if (report?.available && report.window > 0) return { used: report.used, max: report.window };
  const turn = turns.findLast((candidate) => candidate.contextTokens != null && candidate.contextTokens > 0);
  if (turn?.contextTokens == null) return null;
  return { used: turn.contextTokens, max: turn.contextWindow != null && turn.contextWindow > 0 ? turn.contextWindow : null };
}

export function contextOf(thread: ThreadView | undefined): ContextGauge | null {
  if (!thread) return null;
  const report = reports().get(keyOf(thread));
  if (report?.available && report.window > 0) return { used: report.used, window: report.window, report };
  if (thread.threadId !== currentThread()?.threadId) return null;
  const usage = contextUsage(currentTurns(), thread.threadId);
  if (!usage?.max) return null;
  return { used: usage.used, window: usage.max, report: null };
}

export function refreshContext(thread: ThreadView | undefined = currentThread()) {
  if (!thread) return;
  const key = keyOf(thread);
  threadContext(thread.threadId, thread.envId)
    .then((view) => {
      if (view.error) return;
      reports.update((current) => new Map(current).set(key, view));
    })
    .catch(() => {});
}

export function trackContext() {
  let last: { key: string; at: number | null; busy: boolean } | null = null;
  effect(() => {
    const thread = currentThread();
    if (!thread) {
      last = null;
      return;
    }
    const key = keyOf(thread);
    const at = thread.contextUpdatedAt ?? null;
    const busy = thread.busy;
    untracked(() => {
      if (!last || last.key !== key || last.at !== at || (last.busy && !busy)) refreshContext(thread);
      last = { key, at, busy };
    });
  });
}

export function sectionOf(kind: ContextKind): ContextSection {
  switch (kind) {
    case "autocompactBuffer":
    case "freeSpace":
      return "reserve";
    case "mcpToolsDeferred":
    case "systemToolsDeferred":
      return "deferred";
    default:
      return "used";
  }
}

export function toneOf(kind: ContextKind): ContextTone {
  switch (kind) {
    case "messages":
    case "cachedInput":
      return "chart1";
    case "systemPrompt":
    case "newInput":
      return "chart2";
    case "systemTools":
    case "output":
      return "chart3";
    case "mcpTools":
    case "reasoning":
      return "chart4";
    case "autocompactBuffer":
    case "mcpToolsDeferred":
    case "systemToolsDeferred":
      return "buffer";
    case "freeSpace":
      return "free";
    default:
      return "muted";
  }
}

const ORDER: ContextKind[] = [
  "messages",
  "cachedInput",
  "systemPrompt",
  "newInput",
  "systemTools",
  "output",
  "mcpTools",
  "reasoning",
  "skills",
  "customAgents",
  "memoryFiles",
  "mcpInstructions",
  "other",
  "autocompactBuffer",
  "freeSpace",
  "mcpToolsDeferred",
  "systemToolsDeferred",
];

export function orderedSlices(slices: ContextSliceView[]): ContextSliceView[] {
  return [...slices].filter((slice) => slice.tokens > 0).sort((a, b) => ORDER.indexOf(a.kind) - ORDER.indexOf(b.kind));
}
