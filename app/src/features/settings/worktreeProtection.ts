import { t } from "nsh/i18n";
import type { ActionResult, WorktreeProtection } from "../../store/types";
import { removeWorktree } from "../../store/worktrees";

const protections: Record<WorktreeProtection, () => string> = {
  removalIncomplete: () => t("worktree.protection.removalIncomplete"),
  symlink: () => t("worktree.protection.symlink"),
  outsideManaged: () => t("worktree.protection.outsideManaged"),
  notLinked: () => t("worktree.protection.notLinked"),
  external: () => t("worktree.protection.external"),
  nestedRepository: () => t("worktree.protection.nestedRepository"),
  submodules: () => t("worktree.protection.submodules"),
  dirty: () => t("worktree.protection.dirty"),
  ignoredFiles: () => t("worktree.protection.ignoredFiles"),
  running: () => t("worktree.protection.running"),
  sessionOpen: () => t("worktree.protection.sessionOpen"),
  terminalOpen: () => t("worktree.protection.terminalOpen"),
  shared: () => t("worktree.protection.shared"),
  unmerged: () => t("worktree.protection.unmerged"),
  defaultBranchUnknown: () => t("git.action.error.defaultBranchUnknown"),
  operationInProgress: () => t("worktree.protection.operationInProgress"),
  locked: () => t("worktree.protection.locked"),
  orphan: () => t("worktree.protection.orphan"),
  containsProject: () => t("worktree.protection.containsProject"),
  inspectionFailed: () => t("worktree.protection.inspectionFailed"),
  noRule: () => t("worktree.protection.noRule"),
  changedSinceCheck: () => t("worktree.protection.changedSinceCheck"),
  creationInterrupted: () => t("worktree.protection.creationInterrupted"),
};

export function protectionText(reason: WorktreeProtection | null | undefined): string {
  return reason ? protections[reason]() : "";
}

export async function removeCheckout(path: string, envId: string, closeSessions = false): Promise<ActionResult & { recoveredBytes: number }> {
  const result = await removeWorktree(path, envId, closeSessions);
  if (result?.outcome === "removed") return { ok: true, recoveredBytes: result.recoveredBytes };
  return { ok: false, detail: result?.detail || protectionText(result?.reason) || null, recoveredBytes: 0 };
}
