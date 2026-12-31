import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { allThreadsOf, isDone } from "../../store/session";
import { deleteThread, putBack, removeProject, renameProject, renameThread, setPinned } from "../../store/threads";
import { startNewThread, startNewThreadHere, type ProjectTarget } from "../../store/selection";
import type { ProjectView, ThreadView } from "../../store/types";
import type { IconName } from "../../ui/icons";
import { removeCheckout } from "../settings/worktreeProtection";
import { prefs } from "../settings/prefs";
import { markDoneWithUndo } from "../shell/done";
import { confirmAndRun, confirmAndRunIf } from "../../shared/confirm";
import { reportAsync } from "../../shared/feedback";
import { renamed, endRename } from "../../shared/rename";
import { setDrawerOpen, setSettingsOpen } from "../../shared/dialogs";
import { threadTitle } from "../../shared/names";
import { deletionNote, inProject } from "../workstream/actions";
import { whileRemoving } from "./view";

export function newChat(target?: ProjectTarget) {
  setDrawerOpen(false);
  setSettingsOpen(false);
  if (target) startNewThread(target);
  else startNewThreadHere();
}

function togglePin(thread: ThreadView) {
  reportAsync(setPinned(thread, !thread.pinned));
}

function toggleDone(thread: ThreadView) {
  if (isDone(thread)) reportAsync(putBack(thread));
  else markDoneWithUndo(thread);
}

export function pinAction(thread: ThreadView): { icon: IconName; label: string; run: () => void } {
  return {
    icon: thread.pinned ? "unpin" : "pin",
    label: thread.pinned ? t("thread.unpin") : t("thread.pin"),
    run: () => togglePin(thread),
  };
}

export function doneAction(thread: ThreadView): { icon: IconName; label: string; run: () => void } {
  const done = isDone(thread);
  return {
    icon: done ? "reply" : "check",
    label: done ? t("thread.putBack") : t("thread.markDone"),
    run: () => toggleDone(thread),
  };
}

export function finishThreadRename(thread: ThreadView, value: string | null) {
  endRename();
  const title = value === null ? null : renamed(value, thread.title);
  if (title) reportAsync(renameThread(thread, title));
}

export const asksToDelete = (thread: ThreadView) => prefs().confirmDelete || !!deletionNote(thread);

export async function deleteWithConfirm(thread: ThreadView) {
  let worktree: string | null | undefined;
  const choice = await confirmAndRunIf(asksToDelete(thread), {
    title: thread.workstream ? t("workstream.deleteTitle") : t("thread.deleteTitle"),
    target: { icon: "chat", name: threadTitle(thread) },
    body: deletionNote(thread) ?? (inProject(thread) ? t("workstream.chatDeleteBody") : t("thread.deleteBody")),
    action: thread.workstream ? t("workstream.delete") : t("thread.delete"),
    destructive: true,
  }, async () => {
    const deleted = await whileRemoving(thread, () => deleteThread(thread));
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
  }, () => removeCheckout(path, thread.envId), (_, detail) => detail || t("worktree.operationFailed"));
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
