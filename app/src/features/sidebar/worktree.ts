import { t } from "nsh/i18n";
import { rootOf, isLive, isOnline } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { moveToWorktree } from "../../store/worktrees";
import { askConfirm } from "../../shared/confirm";
import { report } from "../../shared/feedback";
import { shortPath } from "../../shared/names";

export function hasLocalCheckout(thread: ThreadView): boolean {
  const branch = thread.gitStatus ? thread.gitStatus.branch : thread.branch;
  return !thread.archived && !thread.worktreePath && !!branch;
}

export function canMoveToWorktree(thread: ThreadView): boolean {
  return isLive() && isOnline(thread.envId) && hasLocalCheckout(thread) && !thread.busy;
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
