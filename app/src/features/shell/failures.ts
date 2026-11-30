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
      return t("failure.unknownThread");
    default:
      return t("failure.generic");
  }
}
