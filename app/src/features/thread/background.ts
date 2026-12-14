import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import type { BackgroundKind, BackgroundWorkView, ItemView } from "../../store/types";

const kindOrder: Record<BackgroundKind, number> = { subagent: 0, command: 1, monitor: 2, backgroundTask: 3 };

const lone: Record<BackgroundKind, () => string> = {
  subagent: () => t("background.lone.subagent"),
  command: () => t("background.lone.command"),
  monitor: () => t("background.lone.monitor"),
  backgroundTask: () => t("background.lone.backgroundTask"),
};

const counted: Record<BackgroundKind, (count: number) => string> = {
  subagent: (count) => tn("background.count.subagent", count),
  command: (count) => tn("background.count.command", count),
  monitor: (count) => tn("background.count.monitor", count),
  backgroundTask: (count) => tn("background.count.backgroundTask", count),
};

const named = (waiting: boolean, label: string) => (waiting ? t("background.waiting", { label }) : t("background.running", { label }));

const grouped = (waiting: boolean, work: string) => (waiting ? t("background.waitingOn", { work }) : t("background.runningWork", { work }));

const nouns: Record<BackgroundKind, () => string> = {
  subagent: () => t("background.noun.subagent"),
  command: () => t("background.noun.command"),
  monitor: () => t("background.noun.monitor"),
  backgroundTask: () => t("background.noun.backgroundTask"),
};

export type BackgroundLine = { waiting: boolean; title: string; detail: string | null };

function commandText(command: string): string {
  return command.trim().split("\n")[0] ?? "";
}

function joinAll(parts: string[]): string {
  if (parts.length <= 1) return parts.join("");
  return `${parts.slice(0, -1).join(t("background.separator"))}${t("background.last")}${parts[parts.length - 1]}`;
}

export function workLabel(work: BackgroundWorkView): string | null {
  if (work.pullRequestNumber != null) return t("background.pullRequest", { number: work.pullRequestNumber });
  if (work.scheduledAt != null) return t("background.scheduledWakeup");
  const label = work.label?.trim();
  if (label) return label;
  const command = work.command ? commandText(work.command) : "";
  return command || null;
}

export function workHeading(work: BackgroundWorkView): string {
  if (work.command && (!work.label?.trim() || work.label.trim() === work.command.trim())) return nouns[work.kind]();
  return workLabel(work) ?? nouns[work.kind]();
}

export function addsToLine(work: BackgroundWorkView): boolean {
  return !!work.childThreadId || (!!work.command && work.command.trim() !== workLabel(work));
}

export function runningOutput(work: BackgroundWorkView, item: ItemView | undefined): ItemView | undefined {
  if (work.kind !== "command" || !item || work.itemId !== item.itemId || item.kind !== "execCommand" || item.status !== "running") return undefined;
  return item.outputHead || item.outputTail ? item : undefined;
}

function compactLabels(work: BackgroundWorkView[]): string[] {
  const watches = work.filter((item) => item.pullRequestNumber != null).map((item) => `#${item.pullRequestNumber}`);
  const rest = work.filter((item) => item.pullRequestNumber == null).map(workLabel).filter((label): label is string => label !== null);
  if (watches.length < 2) return work.map(workLabel).filter((label): label is string => label !== null);
  return [t("background.pullRequests", { numbers: joinAll(watches) }), ...rest];
}

function groups(work: BackgroundWorkView[]): string {
  const counts = new Map<BackgroundKind, number>();
  for (const item of work) counts.set(item.kind, (counts.get(item.kind) ?? 0) + 1);
  const kinds = [...counts.keys()].sort((a, b) => kindOrder[a] - kindOrder[b]);
  return joinAll(kinds.map((kind) => counted[kind](counts.get(kind) ?? 0)));
}

export function splitWork(work: BackgroundWorkView[]): { user: BackgroundWorkView[]; rest: BackgroundWorkView[] } {
  return { user: work.filter((item) => item.needsUserAction), rest: work.filter((item) => !item.needsUserAction) };
}

export function userLine(work: BackgroundWorkView[]): BackgroundLine | null {
  if (work.length === 0) return null;
  return { waiting: true, title: t("background.waitingOnYou"), detail: compactLabels(work).join(t("background.separator")) || null };
}

export function backgroundLine(work: BackgroundWorkView[]): BackgroundLine | null {
  const first = work[0];
  if (first === undefined) return null;
  const waiting = work.some((item) => item.holds);
  const watchesOnly = work.length > 1 && work.every((item) => item.pullRequestNumber != null);
  if (work.length === 1 || watchesOnly) {
    const label = watchesOnly ? (compactLabels(work)[0] ?? null) : workLabel(first);
    if (label === null) {
      return { waiting, title: grouped(waiting, lone[first.kind]()), detail: first.progress ?? null };
    }
    return { waiting, title: named(waiting, label), detail: watchesOnly ? null : first.progress ?? null };
  }
  const active = work.find((item) => item.progress);
  const detail = active ? `${workHeading(active)}: ${active.progress}` : compactLabels(work).join(t("background.separator")) || null;
  return { waiting, title: grouped(waiting, groups(work)), detail };
}
