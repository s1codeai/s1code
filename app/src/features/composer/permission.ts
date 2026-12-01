import { t } from "nsh/i18n";
import type { PermissionMode } from "../../store/client";

export const permissionModes: PermissionMode[] = ["approvalRequired", "autoAcceptEdits", "auto", "fullAccess"];

const labels: Record<PermissionMode, () => string> = {
  approvalRequired: () => t("permission.askEveryTime"),
  autoAcceptEdits: () => t("permission.autoEdit"),
  auto: () => t("permission.auto"),
  fullAccess: () => t("permission.fullAccess"),
};

const hints: Record<PermissionMode, () => string> = {
  approvalRequired: () => t("permission.askEveryTimeHint"),
  autoAcceptEdits: () => t("permission.autoEditHint"),
  auto: () => t("permission.autoHint"),
  fullAccess: () => t("permission.fullAccessHint"),
};

export function permissionLabel(mode: PermissionMode): string {
  return labels[mode]();
}

export function permissionHint(mode: PermissionMode): string {
  return hints[mode]();
}
