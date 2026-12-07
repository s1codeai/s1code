import { t } from "nsh/i18n";
import type { WorktreeProtection } from "../../store/types";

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
