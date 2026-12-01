import { Clipboard } from "nsh";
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
  type ProjectView,
  type ThreadView,
} from "../../store/client";
import { showToast } from "../../ui/Toast";
import { reportAsync } from "../composer/Composer";
import { prefs } from "../settings/prefs";
import { archiveWithConfirm } from "../shell/archive";
import { askConfirm, askText, confirmIf } from "../shell/confirm";

export function togglePin(thread: ThreadView) {
  reportAsync(setPinned(thread, !thread.pinned));
}

export function toggleArchive(thread: ThreadView) {
  if (thread.archived) reportAsync(restoreThread(thread));
  else void archiveWithConfirm(thread);
}

export async function renameWithPrompt(thread: ThreadView) {
  const title = await askText({ title: t("thread.renameTitle"), value: thread.title, action: t("common.save") });
  if (title && title !== thread.title) reportAsync(renameThread(thread, title));
}

export async function deleteWithConfirm(thread: ThreadView) {
  const ok = await confirmIf(prefs().confirmDelete, {
    title: t("settings.archived.deleteTitle"),
    body: t("settings.archived.deleteBody", { title: thread.title || t("thread.untitled") }),
    action: t("settings.archived.delete"),
    destructive: true,
  });
  if (ok) reportAsync(deleteThread(thread));
}

export function copyText(text: string) {
  Clipboard.writeText(text)
    .then((result) => showToast(() => (result === "failed" ? t("toast.copyFailed") : t("toast.copied"))))
    .catch(() => showToast(() => t("toast.copyFailed")));
}

export async function renameWorkspace(project: ProjectView) {
  const name = await askText({ title: t("settings.workspace.rename"), value: project.name, action: t("common.save") });
  if (name && name !== project.name) reportAsync(renameProject(project, name));
}

export async function removeWorkspace(project: ProjectView) {
  const ok = await askConfirm({
    title: t("settings.workspace.removeTitle", { name: project.name }),
    body: tn("settings.workspace.removeBody", allThreadsOf(project).length),
    action: t("settings.workspace.remove"),
    destructive: true,
  });
  if (ok) reportAsync(removeProject(project));
}
