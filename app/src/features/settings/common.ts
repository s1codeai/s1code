import { t } from "nsh/i18n";
import type { AgentStatus, AgentView, ModelView } from "../../store/client";

export function effortLabel(effort: string): string {
  switch (effort) {
    case "minimal":
      return t("effort.minimal");
    case "none":
      return t("effort.none");
    case "low":
      return t("effort.low");
    case "medium":
      return t("effort.medium");
    case "high":
      return t("effort.high");
    case "xhigh":
      return t("effort.xhigh");
    case "max":
      return t("effort.max");
    case "ultra":
      return t("effort.ultra");
    default:
      return effort;
  }
}

export function tierLabel(id: string, name: string): string {
  if (id === "fast") return t("speed.fast");
  return name || id;
}

export function modelName(agent: AgentView | undefined, modelId: string): string {
  return agent?.models.find((model) => model.modelId === modelId)?.name ?? modelId;
}

export function visibleModels(agent: AgentView | undefined): ModelView[] {
  return (agent?.models ?? []).filter((model) => !model.hidden);
}

export function effortsFor(agent: AgentView | undefined, modelId: string): string[] {
  const model = agent?.models.find((candidate) => candidate.modelId === modelId);
  if (model && model.efforts.length > 0) return model.efforts;
  return agent?.efforts ?? [];
}

export function clampEffort(agent: AgentView | undefined, modelId: string, effort: string): string {
  return effort && effortsFor(agent, modelId).includes(effort) ? effort : "";
}

const statusTexts: Record<AgentStatus, () => string> = {
  ready: () => t("settings.status.ready"),
  unauthenticated: () => t("settings.status.signedOut"),
  notInstalled: () => t("settings.status.missing"),
  disabled: () => t("settings.status.disabled"),
  checking: () => t("settings.status.checking"),
};

export function statusText(agent: AgentView): string {
  return statusTexts[agent.status]();
}

type StatusGlyph = "success" | "warning" | "destructive" | "idle" | "spin";

const statusGlyphs: Record<AgentStatus, StatusGlyph> = {
  ready: "success",
  unauthenticated: "warning",
  notInstalled: "destructive",
  checking: "spin",
  disabled: "idle",
};

export function statusGlyph(agent: AgentView): StatusGlyph {
  return statusGlyphs[agent.status];
}
