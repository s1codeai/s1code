import { t } from "nsh/i18n";

export function failureText(code: string | null | undefined): string {
  switch (code) {
    case "scene_read_only":
      return t("failure.sceneReadOnly");
    case "scene_records_approval":
      return t("failure.sceneRecordsApproval");
    case "permission_not_pending":
      return t("failure.permissionNotPending");
    case "empty_message":
      return t("failure.emptyMessage");
    case "unknown_thread":
    case "not_found":
      return t("failure.unknownThread");
    case "disconnected":
      return t("failure.disconnected");
    case "thread_busy":
      return t("failure.threadBusy");
    case "already_resolved":
    case "permission_expired":
      return t("failure.permissionNotPending");
    case "agent_not_found":
      return t("failure.agentNotFound");
    case "agent_start_failed":
    case "agent_crashed":
      return t("failure.agentStartFailed");
    case "agent_auth_required":
      return t("failure.agentAuthRequired");
    case "agent_disabled":
      return t("failure.agentDisabled");
    case "restart_failed":
      return t("failure.restartFailed");
    case "invalid_params":
      return t("failure.invalidFolder");
    default:
      return t("failure.generic");
  }
}
