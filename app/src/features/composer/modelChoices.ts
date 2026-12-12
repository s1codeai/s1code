import { displayModelName, EFFORT_LEVELS, modelVariant, type EffortLevel } from "../../store/models";

type Model = { modelId: string; name: string; efforts?: string[]; isDefault?: boolean; custom?: boolean };
type Variant = { level: EffortLevel; modelId: string };
export type ModelChoice = { modelId: string; name: string; variants: Variant[] };

export function modelChoices(models: Model[]): ModelChoice[] {
  const choices: ModelChoice[] = [];
  const families = new Map<string, ModelChoice>();
  for (const model of models) {
    const variant = modelVariant(model);
    if (!variant) {
      choices.push({ modelId: model.modelId, name: displayModelName(model), variants: [] });
      continue;
    }
    let choice = families.get(variant.familyId);
    if (!choice) {
      choice = { modelId: model.modelId, name: variant.name, variants: [] };
      families.set(variant.familyId, choice);
      choices.push(choice);
    }
    choice.variants.push({ level: variant.level, modelId: model.modelId });
  }
  for (const choice of families.values()) {
    choice.variants.sort((a, b) => EFFORT_LEVELS.indexOf(a.level) - EFFORT_LEVELS.indexOf(b.level));
  }
  return choices;
}

export function defaultVariant(choice: ModelChoice, models: Model[]): string {
  const preferred = choice.variants.find((variant) => models.some((model) => model.modelId === variant.modelId && model.isDefault));
  return (preferred ?? choice.variants.find((variant) => variant.level === "medium") ?? choice.variants[0])?.modelId ?? choice.modelId;
}

export function includesModel(choice: ModelChoice, id: string | undefined): boolean {
  return choice.modelId === id || choice.variants.some((variant) => variant.modelId === id);
}

export function familyVariants(models: Model[], model: Model | undefined): Variant[] {
  if (!model || !modelVariant(model)) return [];
  return modelChoices(models).find((choice) => includesModel(choice, model.modelId))?.variants ?? [];
}

export function modelMatchRank(choice: ModelChoice, query: string, source = ""): number {
  const tokens = [choice.name, choice.modelId, ...choice.variants.map((variant) => variant.modelId)]
    .map((token) => token.toLowerCase());
  if (tokens.includes(query)) return 3;
  if (tokens.some((token) => token.startsWith(query))) return 2;
  if (tokens.some((token) => token.includes(query))) return 1;
  const terms = query.split(/[\s_/-]+/).filter(Boolean);
  const text = [...tokens, source.toLowerCase()].join(" ");
  return terms.length && terms.every((term) => text.includes(term)) ? 1 : 0;
}
