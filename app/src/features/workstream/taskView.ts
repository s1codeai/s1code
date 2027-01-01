import { signal } from "nsh";
import { draftOf, requestDraftFocus, setDraft } from "../../shared/drafts";
import { projectSideOverlay, setProjectSide, uncoverProject } from "../../shared/projectPanel";
import { threadKey } from "../../store/session";
import type { ThreadRef, ThreadView } from "../../store/types";
import { closeProjectViewer } from "./viewer";

export type TaskView = { kind: "new" } | { kind: "task"; taskId: string };
type Shown = { owner: string; view: TaskView; quote: string | null; covered: boolean };

const shown = signal<Shown | null>(null);
const working = signal<ThreadRef | null>(null);

const mine = (project: ThreadRef | undefined) => {
  const current = shown();
  return project && current?.owner === threadKey(project) ? current : undefined;
};

export const taskView = (project: ThreadRef | undefined): TaskView | undefined => mine(project)?.view;
export const taskQuote = (project: ThreadRef | undefined): string | null => mine(project)?.quote ?? null;
export const isTaskOpen = (project: ThreadRef, taskId: string) => {
  const view = taskView(project);
  return view?.kind === "task" && view.taskId === taskId;
};

export const newTaskDraft = (project: ThreadRef) => `task:new:${threadKey(project)}`;

function show(project: ThreadView, view: TaskView) {
  closeProjectViewer();
  const covered = mine(project)?.covered === true || projectSideOverlay(project) !== undefined;
  uncoverProject();
  shown.set({ owner: threadKey(project), view, quote: null, covered });
}

export const openTask = (project: ThreadView, taskId: string) => show(project, { kind: "task", taskId });

export function startTask(project: ThreadView, text = "") {
  show(project, { kind: "new" });
  const key = newTaskDraft(project);
  const kept = draftOf(key);
  if (text && kept !== text) setDraft(key, kept ? `${kept}\n${text}` : text);
  requestDraftFocus(key);
}

export function leaveTask(project: ThreadRef, back = true) {
  const current = mine(project);
  if (!current) return;
  shown.set(null);
  if (back && current.covered) setProjectSide(project, true);
}

export function quoteTask(project: ThreadRef, quote: string | null) {
  shown.update((current) => (current?.owner === threadKey(project) ? { ...current, quote } : current));
  if (quote) requestDraftFocus(project);
}

export const workingChat = () => working();
export const followWorkingChat = (chat: ThreadRef | null) => working.set(chat);
