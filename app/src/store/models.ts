import { Client } from "s1-native";
import { agentsIn, settingsIn } from "./session";
import type { AgentView, ModelSelectionView, ModelView, ThreadView } from "./types";

export function threadModel(thread: ThreadView): ModelSelectionView {
  return { agentId: thread.agentId, modelId: thread.modelId ?? "", effort: thread.effort ?? "", serviceTier: thread.serviceTier ?? "" };
}

export type SelectionResolver = (agentId: string, modelId?: string, current?: ModelSelectionView) => ModelSelectionView;

export function pickerSelection(envId: string, agentId: string, modelId?: string, current?: ModelSelectionView): ModelSelectionView {
  agentsIn(envId);
  settingsIn(envId);
  return Client.pickerSelectionIn(envId, agentId, modelId, current);
}

export const EFFORT_LEVELS = ["none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra"] as const;

export type EffortLevel = (typeof EFFORT_LEVELS)[number];

export const isEffortLevel = (value: string): value is EffortLevel => EFFORT_LEVELS.some((level) => level === value);

export function modelOf(agent: AgentView | undefined, modelId: string): ModelView | undefined {
  return agent?.models.find((model) => model.modelId === modelId);
}

export function modelName(agent: AgentView | undefined, modelId: string): string {
  return modelOf(agent, modelId)?.name ?? modelId;
}

export function defaultEffortOf(agent: AgentView | undefined, modelId: string): string {
  return modelOf(agent, modelId)?.defaultEffort ?? "";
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
  return modelOf(agent, modelId)?.efforts ?? agent?.efforts ?? [];
}
