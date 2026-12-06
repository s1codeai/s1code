import { t } from "nsh/i18n";
import type { AgentView, ModelView } from "../../store/types";

const effortLabels = new Map<string, () => string>([
  ["minimal", () => t("effort.minimal")],
  ["none", () => t("effort.none")],
  ["low", () => t("effort.low")],
  ["medium", () => t("effort.medium")],
  ["high", () => t("effort.high")],
  ["xhigh", () => t("effort.xhigh")],
  ["max", () => t("effort.max")],
  ["ultra", () => t("effort.ultra")],
]);

export function effortLabel(effort: string): string {
  return effortLabels.get(effort)?.() ?? effort;
}

export function tierLabel(id: string, name: string): string {
  if (id === "fast") return t("speed.fast");
  return name || id;
}

export function modelName(agent: AgentView | undefined, modelId: string): string {
  return agent?.models.find((model) => model.modelId === modelId)?.name ?? modelId;
}

export function visibleModels(agent: AgentView | undefined, includeMore = true): ModelView[] {
  return (agent?.models ?? []).filter((model) => !model.hidden && (includeMore || !model.more));
}

export function configuredModel(agent: AgentView, saved: string): string {
  if (saved && agent.models.some((model) => model.modelId === saved)) return saved;
  const visible = visibleModels(agent);
  return visible.find((model) => model.isDefault)?.modelId ?? visible[0]?.modelId ?? "";
}

export function effortsFor(agent: AgentView | undefined, modelId: string): string[] {
  const model = agent?.models.find((candidate) => candidate.modelId === modelId);
  return model?.efforts ?? agent?.efforts ?? [];
}
