import { t } from "nsh/i18n";
import type { ActionCode, ApprovalView } from "../../store/client";
import type { IconName } from "../../ui/icons";
import { relativePath } from "../thread/paths";

type ActionGroup = "execute" | "delete" | "edit" | "fetch" | "generic";

const groups: Record<ActionCode, ActionGroup> = {
  execute: "execute",
  delete: "delete",
  fetch: "fetch",
  edit: "edit",
  create: "edit",
  move: "edit",
  read: "generic",
  search: "generic",
  list: "generic",
  delegate: "generic",
  call: "generic",
};

const actionIcons: Record<ActionGroup, IconName> = {
  execute: "terminal",
  delete: "trash",
  edit: "diff",
  fetch: "cloud",
  generic: "tool",
};

function approvalGroup(approval: ApprovalView): ActionGroup {
  const group = groups[approval.action];
  return group === "generic" && approval.command ? "execute" : group;
}

export function approvalIcon(approval: ApprovalView): IconName {
  return actionIcons[approvalGroup(approval)];
}

export function approvalRequest(approval: ApprovalView, agent: string): string {
  switch (approvalGroup(approval)) {
    case "execute":
      return t("approval.run", { agent });
    case "delete":
      return t("approval.delete", { agent });
    case "edit":
      return t("approval.edit", { agent });
    case "fetch":
      return t("approval.fetch", { agent });
    default:
      return t("approval.generic", { agent });
  }
}

function fallbackSubject(action: ActionCode): string {
  switch (groups[action]) {
    case "execute":
      return t("approval.subject.execute");
    case "delete":
      return t("approval.subject.delete");
    case "edit":
      return t("approval.subject.edit");
    case "fetch":
      return t("approval.subject.fetch");
    default:
      return t("approval.subject.generic");
  }
}

export function approvalSubject(approval: ApprovalView): string {
  if (approval.command) return approval.command;
  if (approval.path) return relativePath(approval.path, approval.cwd ?? undefined);
  return approval.title ?? fallbackSubject(approval.action);
}
