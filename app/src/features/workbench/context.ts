import { signal } from "nsh";
import { t } from "nsh/i18n";
import { clamp } from "../../lib/collections";
import { latest, watch } from "../../lib/reactive";
import { isOnline, threadKey } from "../../store/session";
import { currentThread, currentTurns } from "../../store/selection";
import type { ThreadView, TurnView, ContextKind, ContextReportView, ContextSliceView } from "../../store/types";
import { threadContext } from "../../store/workbench";

export type ContextTone = "chart1" | "chart2" | "chart3" | "chart4" | "muted" | "buffer" | "free";
export type ContextSection = "used" | "reserve" | "deferred";

export type ContextGauge = { used: number; window: number; report: ContextReportView | null };

export type ContextUsage = { used: number; max: number | null };

export function contextPercent(usage: ContextUsage | null) {
  if (!usage?.max) return null;
  return Math.round(clamp((usage.used / usage.max) * 100, 0, 100));
}

const reports = signal<Map<string, ContextReportView>>(new Map());

const currentReport = latest();

export function contextUsage(turns: TurnView[] = currentTurns(), thread = currentThread()): ContextUsage | null {
  const report = thread ? reports().get(threadKey(thread)) : undefined;
  if (report?.available && report.window > 0) return { used: report.used, max: report.window };
  const turn = turns.findLast((candidate) => candidate.contextTokens != null && candidate.contextTokens > 0);
  if (turn?.contextTokens == null) return null;
  return { used: turn.contextTokens, max: turn.contextWindow != null && turn.contextWindow > 0 ? turn.contextWindow : null };
}

export function contextOf(thread: ThreadView | undefined): ContextGauge | null {
  if (!thread) return null;
  const report = reports().get(threadKey(thread));
  if (report?.available && report.window > 0) return { used: report.used, window: report.window, report };
  const current = currentThread();
  if (!current || threadKey(thread) !== threadKey(current)) return null;
  const usage = contextUsage(currentTurns(), thread);
  if (!usage?.max) return null;
  return { used: usage.used, window: usage.max, report: null };
}

function refreshContext(thread: ThreadView | undefined = currentThread()) {
  if (!thread) return;
  const key = threadKey(thread);
  const fresh = currentReport();
  threadContext(thread)
    .then((view) => {
      if (!fresh() || view.error) return;
      reports.update((current) => new Map(current).set(key, view));
    })
    .catch(() => {});
}

export function trackContext() {
  let last: { key: string; at: number | null; busy: boolean } | null = null;
  watch(() => {
    const thread = currentThread();
    return thread && isOnline(thread.envId) ? thread : undefined;
  }, (thread) => {
    if (!thread) {
      currentReport();
      last = null;
      return;
    }
    const key = threadKey(thread);
    const at = thread.contextUpdatedAt ?? null;
    if (!last || last.key !== key || last.at !== at || (last.busy && !thread.busy)) refreshContext(thread);
    last = { key, at, busy: thread.busy };
  });
}

type KindLook = { section: ContextSection; tone: ContextTone; label: () => string };

const kinds: Record<ContextKind, KindLook> = {
  messages: { section: "used", tone: "chart1", label: () => t("context.kind.messages") },
  cachedInput: { section: "used", tone: "chart1", label: () => t("context.kind.cachedInput") },
  systemPrompt: { section: "used", tone: "chart2", label: () => t("context.kind.systemPrompt") },
  newInput: { section: "used", tone: "chart2", label: () => t("context.kind.newInput") },
  systemTools: { section: "used", tone: "chart3", label: () => t("context.kind.systemTools") },
  output: { section: "used", tone: "chart3", label: () => t("context.kind.output") },
  mcpTools: { section: "used", tone: "chart4", label: () => t("context.kind.mcpTools") },
  reasoning: { section: "used", tone: "chart4", label: () => t("context.kind.reasoning") },
  skills: { section: "used", tone: "muted", label: () => t("context.kind.skills") },
  customAgents: { section: "used", tone: "muted", label: () => t("context.kind.customAgents") },
  memoryFiles: { section: "used", tone: "muted", label: () => t("context.kind.memoryFiles") },
  mcpInstructions: { section: "used", tone: "muted", label: () => t("context.kind.mcpInstructions") },
  other: { section: "used", tone: "muted", label: () => t("context.kind.other") },
  autocompactBuffer: { section: "reserve", tone: "buffer", label: () => t("context.kind.autocompactBuffer") },
  freeSpace: { section: "reserve", tone: "free", label: () => t("context.kind.freeSpace") },
  mcpToolsDeferred: { section: "deferred", tone: "buffer", label: () => t("context.kind.mcpToolsDeferred") },
  systemToolsDeferred: { section: "deferred", tone: "buffer", label: () => t("context.kind.systemToolsDeferred") },
};

const ORDER: string[] = Object.keys(kinds);

function lookOf(kind: ContextKind): KindLook | undefined {
  return Object.hasOwn(kinds, kind) ? kinds[kind] : undefined;
}

export function sectionOf(kind: ContextKind): ContextSection {
  return lookOf(kind)?.section ?? "used";
}

export function toneOf(kind: ContextKind): ContextTone {
  return lookOf(kind)?.tone ?? "muted";
}

export function kindLabel(kind: ContextKind): string {
  return lookOf(kind)?.label() ?? t("context.kind.other");
}

export function orderedSlices(slices: ContextSliceView[]): ContextSliceView[] {
  return [...slices].filter((slice) => slice.tokens > 0).sort((a, b) => ORDER.indexOf(a.kind) - ORDER.indexOf(b.kind));
}
