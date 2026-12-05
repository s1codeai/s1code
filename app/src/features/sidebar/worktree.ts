import { t } from "nsh/i18n";
import { rootOf, source, type ThreadView } from "../../store/client";
import { moveToWorktree } from "../../store/worktrees";
import { askConfirm } from "../shell/confirm";
import { report } from "../shell/feedback";
import { shortPath } from "../shell/names";

export function hasLocalCheckout(thread: ThreadView): boolean {
  const branch = thread.gitStatus ? thread.gitStatus.branch : thread.branch;
  return !thread.archived && !thread.worktreePath && !!branch;
}

export function canMoveToWorktree(thread: ThreadView): boolean {
  return source() === "live" && hasLocalCheckout(thread) && !thread.busy;
}

export async function moveThreadToWorktree(thread: ThreadView) {
  if (!canMoveToWorktree(thread)) return;
  const confirmed = await askConfirm({
    title: t("worktree.moveTitle"),
    target: { icon: "folder", name: shortPath(rootOf(thread) ?? "") },
    body: t("worktree.moveHint"),
    action: t("worktree.move"),
  });
  if (confirmed) report(await moveToWorktree(thread));
}
