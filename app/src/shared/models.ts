import { t } from "nsh/i18n";
import { effortId, isEffortLevel, modelFamilyName, modelOf, modelVariant, type EffortLevel } from "../store/models";
import { agentOf } from "../store/session";
import type { ModelView, ThreadView } from "../store/types";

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

export function agentKind(agentId: string, envId: string): string {
  return agentOf(agentId, envId)?.kind ?? agentId;
}

export function threadModelLabel(thread: ThreadView): string {
  const agent = agentOf(thread.agentId, thread.envId);
  const model = modelOf(agent, thread.modelId ?? "");
  const name = model ? modelFamilyName(model) : thread.modelId;
  const level = (model && modelVariant(model)?.level) || thread.effort;
  return [...new Set([agent?.name ?? thread.agentId, name, level && effortLabel(level, model)].filter(Boolean))].join(" · ");
}

export function tierLabel(id: string, name: string): string {
  if (id === "fast" || (id === "priority" && name.toLowerCase() === "fast")) return t("speed.fast");
  if (id === "ultrafast") return t("speed.ultrafast");
  return name || id;
}
