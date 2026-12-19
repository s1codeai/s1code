import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { allThreadsOf } from "../../store/session";
import { deleteThread, removeProject, renameProject, renameThread, restoreThread, setPinned } from "../../store/threads";
import { startNewThread, startNewThreadHere, type ProjectTarget } from "../../store/selection";
import type { ProjectView, ThreadView } from "../../store/types";
import { removeWorktree } from "../../store/worktrees";
import type { IconName } from "../../ui/icons";
import { protectionText } from "../settings/worktreeProtection";
import { prefs } from "../settings/prefs";
import { archiveWithConfirm } from "../shell/archive";
import { confirmAndRun, confirmAndRunIf } from "../../shared/confirm";
import { reportAsync } from "../../shared/feedback";
import { renamed, endRename } from "../../shared/rename";
import { setDrawerOpen } from "../../shared/dialogs";
import { threadTitle } from "../../shared/names";

export function newChat(target?: ProjectTarget) {
  setDrawerOpen(false);
  if (target) startNewThread(target);
  else startNewThreadHere();
}

function togglePin(thread: ThreadView) {
  reportAsync(setPinned(thread, !thread.pinned));
}

function toggleArchive(thread: ThreadView) {
  if (thread.archived) reportAsync(restoreThread(thread));
  else void archiveWithConfirm(thread);
}

export function pinAction(thread: ThreadView): { icon: IconName; label: string; run: () => void } {
  return {
    icon: thread.pinned ? "unpin" : "pin",
    label: thread.pinned ? t("thread.unpin") : t("thread.pin"),
    run: () => togglePin(thread),
  };
}

export function archiveAction(thread: ThreadView): { icon: IconName; label: string; run: () => void } {
  return {
    icon: thread.archived ? "unarchive" : "archive",
    label: thread.archived ? t("thread.unarchive") : t("more.archive"),
    run: () => toggleArchive(thread),
  };
}


export function finishThreadRename(thread: ThreadView, value: string | null) {
  endRename();
  const title = value === null ? null : renamed(value, thread.title);
  if (title) reportAsync(renameThread(thread, title));
}

export async function deleteWithConfirm(thread: ThreadView) {
  let worktree: string | null | undefined;
  const choice = await confirmAndRunIf(prefs().confirmDelete, {
    title: t("settings.archived.deleteTitle"),
    target: { icon: "chat", name: threadTitle(thread) },
    body: t("settings.archived.deleteBody"),
    action: t("settings.archived.delete"),
    destructive: true,
  }, async () => {
    const deleted = await deleteThread(thread);
    worktree = deleted.id;
    return deleted;
  });
  const path = worktree;
  if (choice === "cancel" || !path) return;
  await confirmAndRun({
    title: t("worktree.alsoRemove"),
    target: { icon: "branch", name: path },
    body: t("worktree.alsoRemoveHint"),
    action: t("worktree.remove"),
    destructive: true,
  }, async () => {
    const removed = await removeWorktree(path, thread.envId);
    if (removed?.outcome === "removed") return { ok: true };
    return { ok: false, detail: removed?.detail || protectionText(removed?.reason) || null };
  }, (_, detail) => detail || t("worktree.operationFailed"));
}

export function finishWorkspaceRename(project: ProjectView, value: string | null) {
  endRename();
  const name = value === null ? null : renamed(value, project.name);
  if (name) reportAsync(renameProject(project, name));
}

export async function removeWorkspace(project: ProjectView) {
  await confirmAndRun({
    title: t("settings.workspace.removeTitle"),
    target: { icon: "folder", name: project.name },
    body: tn("settings.workspace.removeBody", allThreadsOf(project).length),
    action: t("settings.workspace.remove"),
    destructive: true,
  }, () => removeProject(project));
}
