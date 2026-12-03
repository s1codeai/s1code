type Model = { modelId: string; name: string; efforts: string[] };
type Variant = { level: string; modelId: string };
export type ModelChoice = { modelId: string; name: string; variants: Variant[] };

const levels = ["none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra"];

export function modelChoices(models: Model[]): ModelChoice[] {
  const choices: ModelChoice[] = [];
  const families = new Map<string, ModelChoice>();
  for (const model of models) {
    const match = /^(.+) \((\w+)\)$/.exec(model.name);
    const level = match?.[2]?.toLowerCase() ?? "";
    if (!match || model.efforts.length || !levels.includes(level) || !model.modelId.endsWith(`-${level}`)) {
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
    choice.variants.sort((a, b) => levels.indexOf(a.level) - levels.indexOf(b.level));
  }
  return choices;
}
