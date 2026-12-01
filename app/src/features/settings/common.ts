import { t } from "nsh/i18n";
import type { ActionResult, AgentView, FailureCode, ModelView } from "../../store/client";
import { showToast } from "../../ui/Toast";
import { failureText } from "../shell/failures";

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

export function statusText(agent: AgentView): string {
  switch (agent.status) {
    case "ready":
      return t("settings.status.ready");
    case "unauthenticated":
      return t("settings.status.signedOut");
    case "not_installed":
      return t("settings.status.missing");
    case "disabled":
      return t("settings.status.disabled");
    default:
      return t("settings.status.checking");
  }
}

export function statusGlyph(agent: AgentView): "success" | "warning" | "destructive" | "idle" | "spin" {
  switch (agent.status) {
    case "ready":
      return "success";
    case "unauthenticated":
      return "warning";
    case "not_installed":
      return "destructive";
    case "checking":
      return "spin";
    default:
      return "idle";
  }
}

function settingFailure(code: FailureCode | null | undefined): string {
  return code === "invalidParams" ? t("failure.invalidSetting") : failureText(code);
}

export function persist(pending: Promise<ActionResult>) {
  pending
    .then((result) => {
      if (!result.ok) showToast(() => settingFailure(result.code));
    })
    .catch(() => showToast(() => failureText(null)));
}

export function shortPath(path: string): string {
  return path.replace(/^\/(Users|home)\/[^/]+(?=\/|$)/, "~");
}
