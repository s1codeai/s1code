import { openWorkbench } from "../../shared/panes";
import { showProjectPage, showProjectPost } from "../../shared/projectPanel";
import { threadOf } from "../../store/session";
import type { ProjectItemKind, SelectionContextView, ThreadView } from "../../store/types";
import { showProjectFile } from "./viewer";

const opens: Record<ProjectItemKind, (project: ThreadView, id: string, record: SelectionContextView) => void> = {
  post: (project, id) => showProjectPost(project, id),
  memory: (project, _, record) => showProjectPage(project, { kind: "memory", text: record.excerpt }),
  watch: (project, id) => showProjectPage(project, { kind: "watch", watchId: id }),
  routine: (project, id) => showProjectPage(project, { kind: "routine", routineId: id }),
  file: (project, id) => showProjectFile(project, id),
};

export function projectOfThread(threadId: string | null, envId: string): ThreadView | undefined {
  const thread = threadId ? threadOf(threadId, envId) : undefined;
  if (!thread || thread.workstream) return thread;
  const parent = thread.parentThreadId ? threadOf(thread.parentThreadId, envId) : undefined;
  return parent?.workstream ? parent : undefined;
}

export function openProjectItem(project: ThreadView, record: SelectionContextView) {
  if (!record.projectItem) return;
  if (record.projectItem !== "file") openWorkbench("workstream");
  opens[record.projectItem](project, record.projectItemId ?? "", record);
}
