import { t } from "nsh/i18n";
import { isEffortLevel, type EffortLevel } from "../store/models";

const effortLabels: Record<EffortLevel, () => string> = {
  none: () => t("effort.none"),
  minimal: () => t("effort.minimal"),
  low: () => t("effort.low"),
  medium: () => t("effort.medium"),
  high: () => t("effort.high"),
  xhigh: () => t("effort.xhigh"),
  max: () => t("effort.max"),
  ultra: () => t("effort.ultra"),
};

export function effortLabel(effort: string): string {
  return isEffortLevel(effort) ? effortLabels[effort]() : effort;
}

export function tierLabel(id: string, name: string): string {
  if (id === "fast") return t("speed.fast");
  return name || id;
}
