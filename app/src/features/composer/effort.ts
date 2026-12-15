import { effortLabel } from "../../shared/models";
import { modelOf, visibleModels } from "../../store/models";
import type { AgentView, ModelSelectionView, ModelView } from "../../store/types";
import { defaultVariant, familyVariants, modelChoices, includesModel } from "./modelChoices";

export type EffortStop = { id: string; label: string };

export type EffortState = {
  model?: ModelView;
  variants: { level: string; modelId: string }[];
  levels: string[];
  stops: EffortStop[];
  level: string;
  fallback: string;
  persistent: boolean;
  canPersist: boolean;
  description: string;
  persistentDescription: string;
};

const isDefault = (level: string) => !level || level === "default";

export function effortState(agent: AgentView | undefined, selection: ModelSelectionView | undefined): EffortState {
  const model = modelOf(agent, selection?.modelId ?? "");
  const models = visibleModels(agent);
  const variants = familyVariants(models, model);
  const choice = modelChoices(models).find((entry) => includesModel(entry, model?.modelId));
  const standard = choice?.variants.length ? defaultVariant(choice, models) : undefined;
  const levels = variants.length ? variants.map((variant) => variant.level) : model?.efforts ?? [];
  const level = variants.find((variant) => variant.modelId === model?.modelId)?.level ?? selection?.effort ?? "";
  const described = (id: string) => model?.effortNames.find((entry) => entry.id === id)?.description ?? "";
  return {
    model,
    variants,
    levels,
    stops: levels.filter((id) => !isDefault(id) && id !== "persistent").map((id) => ({ id, label: effortLabel(id, model) })),
    level,
    fallback: variants.find((variant) => variant.modelId === standard)?.level ?? model?.defaultEffort ?? "",
    persistent: level === "persistent",
    canPersist: levels.includes("persistent"),
    description: described(level),
    persistentDescription: described("persistent"),
  };
}

export function effortEnergy(state: EffortState): number {
  if (state.persistent) return 1;
  if (!state.stops.length) return 0.35;
  if (state.level === "off" || state.level === "none") return 0;
  const index = state.stops.findIndex((stop) => stop.id === state.level);
  if (index < 0) return 0.3;
  return state.stops.length < 2 ? 0.5 : 0.06 + (0.94 * index) / (state.stops.length - 1);
}
