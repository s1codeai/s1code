import { t } from "nsh/i18n";
import type { ApprovalView } from "../../store/client";

type ActionGroup = "execute" | "delete" | "edit" | "fetch" | "generic";

function groupOf(action: string): ActionGroup {
  switch (action) {
    case "execute":
    case "delete":
    case "fetch":
      return action;
    case "edit":
    case "create":
    case "move":
      return "edit";
    default:
      return "generic";
  }
}

export function approvalRequest(approval: ApprovalView, agent: string): string {
  switch (groupOf(approval.action)) {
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

function fallbackSubject(action: string): string {
  switch (groupOf(action)) {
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
  return approval.command ?? approval.path ?? approval.title ?? fallbackSubject(approval.action);
}
