import { t } from "nsh/i18n";
import type { ActionCode, ApprovalView } from "../../store/types";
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

const texts: Record<ActionGroup, { icon: IconName; request: (agent: string) => string; subject: () => string }> = {
  execute: { icon: "terminal", request: (agent) => t("approval.run", { agent }), subject: () => t("approval.subject.execute") },
  delete: { icon: "trash", request: (agent) => t("approval.delete", { agent }), subject: () => t("approval.subject.delete") },
  edit: { icon: "diff", request: (agent) => t("approval.edit", { agent }), subject: () => t("approval.subject.edit") },
  fetch: { icon: "cloud", request: (agent) => t("approval.fetch", { agent }), subject: () => t("approval.subject.fetch") },
  generic: { icon: "tool", request: (agent) => t("approval.generic", { agent }), subject: () => t("approval.subject.generic") },
};

function approvalGroup(approval: ApprovalView): ActionGroup {
  const group = groups[approval.action];
  return group === "generic" && approval.command ? "execute" : group;
}

export function approvalIcon(approval: ApprovalView): IconName {
  return texts[approvalGroup(approval)].icon;
}

export function approvalRequest(approval: ApprovalView, agent: string): string {
  return texts[approvalGroup(approval)].request(agent);
}

export function approvalSubject(approval: ApprovalView): string {
  if (approval.command) return approval.command;
  if (approval.path) return relativePath(approval.path, approval.cwd ?? undefined);
  return approval.title ?? texts[groups[approval.action]].subject();
}
