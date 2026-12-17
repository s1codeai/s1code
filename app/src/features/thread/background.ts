import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import type { BackgroundKind, BackgroundWorkView, ItemView } from "../../store/types";

const nouns: Record<BackgroundKind, () => string> = {
  subagent: () => t("background.noun.subagent"),
  command: () => t("background.noun.command"),
  monitor: () => t("background.noun.monitor"),
  backgroundTask: () => t("background.noun.backgroundTask"),
};

function commandText(command: string): string {
  return command.trim().split("\n")[0] ?? "";
}

export function workLabel(work: BackgroundWorkView): string | null {
  if (work.pullRequestNumber != null) return t("background.pullRequest", { number: work.pullRequestNumber });
  if (work.scheduledAt != null) return t("background.scheduledWakeup");
  const label = work.label?.trim();
  if (label) return label;
  const command = work.command ? commandText(work.command) : "";
  return command || null;
}

export const workName = (work: BackgroundWorkView): string => workLabel(work) ?? nouns[work.kind]();

export function workHeading(work: BackgroundWorkView): string {
  if (work.command && (!work.label?.trim() || work.label.trim() === work.command.trim())) return nouns[work.kind]();
  return workName(work);
}

export function runningOutput(work: BackgroundWorkView, item: ItemView | undefined): ItemView | undefined {
  if (work.kind !== "command" || !item || work.itemId !== item.itemId || item.kind !== "execCommand" || item.status !== "running") return undefined;
  return item.outputHead || item.outputTail ? item : undefined;
}

export function splitWork(work: BackgroundWorkView[]): { user: BackgroundWorkView[]; rest: BackgroundWorkView[] } {
  return { user: work.filter((item) => item.needsUserAction), rest: work.filter((item) => !item.needsUserAction) };
}

export type BackgroundEntry = {
  id: string;
  name: string;
  detail?: string;
  since?: number;
  childThreadId?: string;
  asking: boolean;
};

export type AskingChild = { threadId: string; title: string };

export function backgroundEntries(work: BackgroundWorkView[], asking: AskingChild[]): BackgroundEntry[] {
  const waiting = new Set(asking.map((child) => child.threadId));
  const listed = work.map((item): BackgroundEntry => ({
    id: item.taskId,
    name: workName(item),
    detail: item.progress ?? undefined,
    since: item.startedAt ?? undefined,
    childThreadId: item.childThreadId ?? undefined,
    asking: !!item.childThreadId && waiting.has(item.childThreadId),
  }));
  const known = new Set(listed.map((entry) => entry.childThreadId));
  return [
    ...listed,
    ...asking.filter((child) => !known.has(child.threadId)).map((child) => ({ id: child.threadId, name: child.title, childThreadId: child.threadId, asking: true })),
  ];
}

export function entriesLabel(entries: BackgroundEntry[]): string {
  const [only, ...more] = entries;
  if (!only) return "";
  return more.length ? tn("background.count", entries.length) : only.name;
}
