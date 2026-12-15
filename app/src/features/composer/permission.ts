import { t } from "nsh/i18n";
import type { PermissionMode } from "../../store/types";
import type { IconName } from "../../ui/icons";

export const permissionModes: PermissionMode[] = ["approvalRequired", "autoAcceptEdits", "auto", "fullAccess"];

export function supportedMode(modes: PermissionMode[], preferred: PermissionMode): PermissionMode {
  return permissionModes.filter((mode) => modes.includes(mode) && permissionModes.indexOf(mode) <= permissionModes.indexOf(preferred)).pop() ?? "approvalRequired";
}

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

export const permissionIcons: Record<PermissionMode, IconName> = {
  approvalRequired: "ask-first",
  autoAcceptEdits: "auto-edit",
  auto: "auto-review",
  fullAccess: "full-access",
};

export const permissionTone = (mode: PermissionMode) => mode === "fullAccess" ? "warning" as const : undefined;

export function permissionLabel(mode: PermissionMode): string {
  return labels[mode]();
}

export function permissionHint(mode: PermissionMode): string {
  return hints[mode]();
}
