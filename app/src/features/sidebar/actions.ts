import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import {
  allThreadsOf,
  deleteThread,
  removeProject,
  renameProject,
  renameThread,
  restoreThread,
  setPinned,
  startNewThread,
  type ProjectView,
  type ThreadView,
} from "../../store/client";
import { removeWorktree } from "../../store/worktrees";
import { showToast } from "../../ui/Toast";
import { protectionText } from "../settings/worktreeProtection";
import { prefs } from "../settings/prefs";
import { archiveWithConfirm } from "../shell/archive";
import { askConfirm, confirmIf } from "../shell/confirm";
import { report, reportAsync } from "../shell/feedback";
import { renamed } from "../shell/rename";
import { endRename, setDrawerOpen } from "../shell/state";

export function newChat(projectId?: string) {
  setDrawerOpen(false);
  startNewThread(projectId);
}

export function togglePin(thread: ThreadView) {
  reportAsync(setPinned(thread, !thread.pinned));
}

export function toggleArchive(thread: ThreadView) {
  if (thread.archived) reportAsync(restoreThread(thread));
  else void archiveWithConfirm(thread);
}

export const threadKey = (thread: ThreadView) => `${thread.envId}/${thread.threadId}`;

export function finishThreadRename(thread: ThreadView, value: string | null) {
  endRename();
  const title = value === null ? null : renamed(value, thread.title);
  if (title) reportAsync(renameThread(thread, title));
}

export async function deleteWithConfirm(thread: ThreadView) {
  const ok = await confirmIf(prefs().confirmDelete, {
    title: t("settings.archived.deleteTitle"),
    target: { icon: "chat", name: thread.title || t("thread.untitled") },
    body: t("settings.archived.deleteBody"),
    action: t("settings.archived.delete"),
    destructive: true,
  });
  if (!ok) return;
  const deleted = await deleteThread(thread);
  if (!deleted.ok) {
    report(deleted);
    return;
  }
  const worktree = deleted.id;
  if (!worktree) return;
  const remove = await askConfirm({
    title: t("worktree.alsoRemove"),
    target: { icon: "branch", name: worktree },
    body: t("worktree.alsoRemoveHint"),
    action: t("worktree.remove"),
    destructive: true,
  });
  if (!remove) {
    showToast(() => t("worktree.keptAfterDelete"));
    return;
  }
  const removed = await removeWorktree(worktree);
  if (removed?.outcome !== "removed") {
    showToast(() => removed?.detail || protectionText(removed?.reason) || t("worktree.operationFailed"));
  }
}

export function finishWorkspaceRename(project: ProjectView, value: string | null) {
  endRename();
  const name = value === null ? null : renamed(value, project.name);
  if (name) reportAsync(renameProject(project, name));
}

export async function removeWorkspace(project: ProjectView) {
  const ok = await askConfirm({
    title: t("settings.workspace.removeTitle"),
    target: { icon: "folder", name: project.name },
    body: tn("settings.workspace.removeBody", allThreadsOf(project).length),
    action: t("settings.workspace.remove"),
    destructive: true,
  });
  if (ok) reportAsync(removeProject(project));
}
