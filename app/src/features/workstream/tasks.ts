import { t } from "nsh/i18n";
import type { TaskEventKind, TaskEventView, TaskGroup, TaskRowView, TaskTrouble } from "../../store/types";

export const TASK_ROWS = 5;
export const TASK_MORE = 20;

export const taskGroups: TaskGroup[] = ["you", "working", "queued", "idea"];

export const groupLabels: Record<TaskGroup, () => string> = {
  you: () => t("task.group.you"),
  working: () => t("task.group.working"),
  queued: () => t("task.group.queued"),
  idea: () => t("task.group.idea"),
  done: () => t("workstream.group.done"),
};

const newest: Partial<Record<TaskGroup, (task: TaskRowView) => number>> = { idea: (task) => task.createdAt, done: (task) => task.updatedAt };
export function inGroup(tasks: TaskRowView[], group: TaskGroup) {
  const found = tasks.filter((task) => task.group === group);
  const at = newest[group];
  return at ? found.sort((a, b) => at(b) - at(a)) : found;
}

export const mayStart = (task: TaskRowView) => task.stage === "idea" && !task.question;

const waitsFor: Record<TaskGroup, (task: TaskRowView) => string> = {
  you: (task) => {
    if (task.stuck) return t("task.why.stuck");
    if (task.question || task.asks) return t("task.why.question");
    return t("task.why.ready");
  },
  working: () => "",
  queued: () => "",
  idea: (task) => (task.question ? t("task.why.asks") : ""),
  done: () => "",
};
export const taskWhy = (task: TaskRowView) => waitsFor[task.group](task);

export type ShownRows = { rows: TaskRowView[]; hidden: number };

export function shownRows(tasks: TaskRowView[], limit: number, keeps: (task: TaskRowView) => boolean): ShownRows {
  if (tasks.length <= limit) return { rows: tasks, hidden: 0 };
  const rows = tasks.filter((task, index) => index < limit || keeps(task));
  return { rows, hidden: tasks.length - rows.length };
}

export const chatsOfTasks = (tasks: TaskRowView[]) => new Set(tasks.flatMap((task) => [task.chat, task.reviewer].flatMap((chat) => chat ?? [])));

export const partsOf = (tasks: TaskRowView[], note: string) => tasks.filter((task) => task.note === note);

const quoted = (text: string | null | undefined) => text?.trim() ?? "";

const events: Record<TaskEventKind, (event: TaskEventView, said: string[]) => string> = {
  said: (_, said) => (said.length ? t("task.event.saidText", { text: said.join("\n") }) : t("task.event.said")),
  noted: () => t("task.event.noted"),
  found: (event) => (event.text ? t("task.event.foundText", { task: event.text }) : t("task.event.found")),
  edited: (event) => (event.byUser ? t("task.event.editedByYou") : t("task.event.edited")),
  joined: () => t("task.event.joined"),
  started: (event) => (event.byUser ? t("task.event.startedByYou") : t("task.event.started")),
  shelved: () => t("task.event.shelved"),
  working: () => t("task.event.working"),
  reviewing: () => t("task.event.reviewing"),
  sentBack: (event) => t("task.event.sentBack", { text: quoted(event.text) }),
  passed: () => t("task.event.passed"),
  answered: (event) => t("task.event.answered", { text: quoted(event.text) }),
  stuck: (event) => (event.text ? t("task.event.stuckText", { text: quoted(event.text) }) : t("task.event.stuck")),
  merged: () => t("task.event.merged"),
  accepted: () => t("task.event.accepted"),
  finished: () => t("task.event.finished"),
};
export const eventText = (event: TaskEventView, said: string[]) => events[event.kind](event, said);

const troubles: Record<TaskTrouble, () => string> = {
  needs: () => t("task.trouble.needs"),
  silent: () => t("task.trouble.silent"),
  failed: () => t("task.trouble.failed"),
  sentBack: () => t("task.trouble.sentBack"),
  closed: () => t("task.trouble.closed"),
  notStarted: () => t("task.trouble.notStarted"),
};
export const troubleText = (trouble: TaskTrouble) => troubles[trouble]();
