import { EFFORT_LEVELS, isEffortLevel, type EffortLevel } from "../../store/models";

type Model = { modelId: string; name: string; efforts?: string[]; isDefault?: boolean };
type Variant = { level: EffortLevel; modelId: string };
export type ModelChoice = { modelId: string; name: string; variants: Variant[] };

export function modelChoices(models: Model[]): ModelChoice[] {
  const choices: ModelChoice[] = [];
  const families = new Map<string, ModelChoice>();
  for (const model of models) {
    const match = /^(.+) \((\w+)\)$/.exec(model.name);
    const level = match?.[2]?.toLowerCase() ?? "";
    if (!match || model.efforts?.length || !isEffortLevel(level) || !model.modelId.endsWith(`-${level}`)) {
      choices.push({ ...model, variants: [] });
      continue;
    }
    const familyId = model.modelId.slice(0, -(level.length + 1));
    let choice = families.get(familyId);
    if (!choice) {
      choice = { modelId: model.modelId, name: match[1] ?? model.name, variants: [] };
      families.set(familyId, choice);
      choices.push(choice);
    }
    choice.variants.push({ level, modelId: model.modelId });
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

export function familyName(models: Model[], modelId: string): string | undefined {
  return modelChoices(models).find((choice) => choice.modelId === modelId || choice.variants.some((variant) => variant.modelId === modelId))?.name;
}

export function modelMatchRank(choice: ModelChoice, query: string): number {
  const tokens = [choice.name, choice.modelId, ...choice.variants.map((variant) => variant.modelId)]
    .map((token) => token.toLowerCase());
  if (tokens.includes(query)) return 3;
  if (tokens.some((token) => token.startsWith(query))) return 2;
  return tokens.some((token) => token.includes(query)) ? 1 : 0;
}
