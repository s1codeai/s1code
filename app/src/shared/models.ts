import { t } from "nsh/i18n";
import { effortId, isEffortLevel, type EffortLevel } from "../store/models";
import type { ModelView } from "../store/types";

const effortLabels: Record<EffortLevel, () => string> = {
  off: () => t("effort.off"),
  none: () => t("effort.none"),
  minimal: () => t("effort.minimal"),
  low: () => t("effort.low"),
  medium: () => t("effort.medium"),
  high: () => t("effort.high"),
  xhigh: () => t("effort.xhigh"),
  max: () => t("effort.max"),
  ultra: () => t("effort.ultra"),
  persistent: () => t("effort.persistent"),
};

export function effortLabel(effort: string, model?: ModelView): string {
  const name = model?.effortNames.find((entry) => entry.id === effort)?.name.trim();
  if (name && effortId(name) !== effort) return name;
  if (!effort || effort === "default") return t("picker.default");
  return isEffortLevel(effort) ? effortLabels[effort]() : name || effort;
}

export function tierLabel(id: string, name: string): string {
  if (id === "fast" || (id === "priority" && name.toLowerCase() === "fast")) return t("speed.fast");
  if (id === "ultrafast") return t("speed.ultrafast");
  return name || id;
}
