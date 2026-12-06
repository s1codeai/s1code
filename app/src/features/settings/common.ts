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
