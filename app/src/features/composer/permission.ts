import { t } from "nsh/i18n";

export const permissionModes = ["approval-required", "auto-accept-edits", "full-access"] as const;

export function permissionLabel(mode: string): string {
  switch (mode) {
    case "auto-accept-edits":
      return t("permission.autoEdit");
    case "full-access":
      return t("permission.fullAccess");
    default:
      return t("permission.askEveryTime");
  }
}

export function permissionHint(mode: string): string {
  switch (mode) {
    case "auto-accept-edits":
      return t("permission.autoEditHint");
    case "full-access":
      return t("permission.fullAccessHint");
    default:
      return t("permission.askEveryTimeHint");
  }
}
