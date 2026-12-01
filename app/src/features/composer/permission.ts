import { t } from "nsh/i18n";
import type { PermissionMode } from "../../store/client";

export const permissionModes: PermissionMode[] = ["approvalRequired", "autoAcceptEdits", "fullAccess"];

const labels: Record<PermissionMode, () => string> = {
  approvalRequired: () => t("permission.askEveryTime"),
  autoAcceptEdits: () => t("permission.autoEdit"),
  fullAccess: () => t("permission.fullAccess"),
};

const hints: Record<PermissionMode, () => string> = {
  approvalRequired: () => t("permission.askEveryTimeHint"),
  autoAcceptEdits: () => t("permission.autoEditHint"),
  fullAccess: () => t("permission.fullAccessHint"),
};

export function permissionLabel(mode: PermissionMode): string {
  return labels[mode]();
}

export function permissionHint(mode: PermissionMode): string {
  return hints[mode]();
}
