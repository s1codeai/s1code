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

export const EFFORT_LEVELS = ["off", "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra", "persistent"] as const;

export type EffortLevel = (typeof EFFORT_LEVELS)[number];

export const isEffortLevel = (value: string): value is EffortLevel => EFFORT_LEVELS.some((level) => level === value);

export function effortId(label: string): string {
  return label.toLowerCase().replace(/^extra[ -]?high$/, "xhigh");
}

export function modelOf(agent: AgentView | undefined, modelId: string): ModelView | undefined {
  return agent?.models.find((model) => model.modelId === modelId);
}

type ModelName = Pick<ModelView, "modelId" | "name"> & { custom?: boolean };

export function displayModelName(model: ModelName): string {
  const name = model.name.trim() || model.modelId;
  if (model.custom) return name;
  const slug = /^(?:(?:openai\.)?gpt-(\d+(?:\.\d+)*[a-z]?)|deepseek-(v\d+(?:\.\d+)*))((?:-[a-z0-9]+)*)$/i.exec(name);
  if (!slug) return name;
  const prefix = slug[1] ? `GPT-${slug[1]}` : `DeepSeek ${slug[2]?.toUpperCase()}`;
  const suffix = (slug[3] ?? "").replace(/-([a-z0-9])/gi, (_, first: string) => ` ${first.toUpperCase()}`);
  return prefix + suffix;
}

export function modelName(agent: AgentView | undefined, modelId: string): string {
  const model = modelOf(agent, modelId);
  return model ? displayModelName(model) : modelId;
}

export function modelVariant(model: ModelName & { efforts?: string[] }) {
  if (model.efforts?.length || model.custom) return undefined;
  const match = /^(.+) \(([^()]+)\)$/.exec(model.name);
  if (!match?.[1] || !match[2]) return undefined;
  const level = effortId(match[2]);
  if (!isEffortLevel(level) || !model.modelId.endsWith(`-${level}`)) return undefined;
  return { level, name: match[1], familyId: model.modelId.slice(0, -(level.length + 1)) };
}

export function modelFamilyName(model: ModelName & { efforts?: string[] }): string {
  return modelVariant(model)?.name ?? displayModelName(model);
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
  return modelOf(agent, modelId)?.efforts ?? [];
}
