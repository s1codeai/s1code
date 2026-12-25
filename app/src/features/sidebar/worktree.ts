import { t } from "nsh/i18n";
import { rootOf, isLive, isOnline } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { moveToWorktree } from "../../store/worktrees";
import { confirmAndRun } from "../../shared/confirm";
import { shortPath } from "../../shared/names";

export function hasLocalCheckout(thread: ThreadView): boolean {
  const branch = thread.gitStatus ? thread.gitStatus.branch : thread.branch;
  return !thread.cloud && !thread.handoff?.frozen && !thread.archived && !thread.worktreePath && !!branch;
}

export function canMoveToWorktree(thread: ThreadView): boolean {
  return isLive() && isOnline(thread.envId) && hasLocalCheckout(thread) && !thread.busy;
}

export async function moveThreadToWorktree(thread: ThreadView) {
  if (!canMoveToWorktree(thread)) return;
  await confirmAndRun({
    title: t("worktree.moveTitle"),
    target: { icon: "folder", name: shortPath(rootOf(thread) ?? "") },
    body: t("worktree.moveHint"),
    action: t("worktree.move"),
  }, () => moveToWorktree(thread));
}
