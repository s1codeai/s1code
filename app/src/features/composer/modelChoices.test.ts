import { expect, test } from "nsh/test";
import { defaultVariant, modelChoices, modelMatchRank } from "./modelChoices";

test("agy model families expose only native variant ids in their reasoning choices", () => {
  const model = (modelId: string, name: string) => ({ modelId, name, efforts: [], serviceTiers: [], hidden: false, custom: false });
  const choices = modelChoices([
    model("gemini-4-neon-high", "Gemini 4 Neon (High)"),
    model("gemini-4-neon-low", "Gemini 4 Neon (Low)"),
    model("gemini-pro-orchestrator", "Orchestrator (Carbon)"),
  ]);
  expect(choices.map((choice) => choice.name)).toEqual(["Gemini 4 Neon", "Orchestrator (Carbon)"]);
  expect(choices[0]?.variants).toEqual([
    { level: "low", modelId: "gemini-4-neon-low" },
    { level: "high", modelId: "gemini-4-neon-high" },
  ]);
});

test("cross-agent search ranks exact names and prefixes ahead of variant substring matches", () => {
  const [choice] = modelChoices([
    { modelId: "gemini-4-neon-high", name: "Gemini 4 Neon (High)" },
    { modelId: "gemini-4-neon-low", name: "Gemini 4 Neon (Low)" },
  ]);
  expect(modelMatchRank(choice!, "gemini-4-neon-low")).toBe(3);
  expect(modelMatchRank(choice!, "gemini 4")).toBe(2);
  expect(modelMatchRank(choice!, "neon-low")).toBe(1);
  expect(modelMatchRank(choice!, "codex")).toBe(0);
});

test("the picker formats model slugs while retaining the original ids and user names", () => {
  const models = [
    { modelId: "openai.gpt-6.2-sol", name: "openai.gpt-6.2-sol" },
    { modelId: "internal", name: "deepseek-v4-flash" },
    { modelId: "a/b", name: "Team / Research" },
    { modelId: "raw", name: "alpha-42" },
    { modelId: "custom", name: "gpt-6.2-sol", custom: true },
  ];
  const choices = modelChoices(models);
  expect(choices.map((choice) => choice.name)).toEqual(["GPT-6.2 Sol", "DeepSeek V4 Flash", "Team / Research", "alpha-42", "gpt-6.2-sol"]);
  expect(choices.map((choice) => choice.modelId)).toEqual(models.map((model) => model.modelId));
  expect(modelMatchRank(choices[0]!, "gpt 6.2 sol") > 0).toBe(true);
  expect(modelMatchRank(choices[0]!, "openai.gpt-6.2-sol")).toBe(3);
});

test("effort families understand alternate spelling and ignore models with explicit controls", () => {
  const choices = modelChoices([
    { modelId: "gemini-4-neon-xhigh", name: "Gemini 4 Neon (Extra High)" },
    { modelId: "gemini-4-neon-low", name: "Gemini 4 Neon (Low)" },
    { modelId: "other-high", name: "Other (High)", efforts: ["quiet", "deep"] },
  ]);
  expect(choices.map((choice) => choice.name)).toEqual(["Gemini 4 Neon", "Other (High)"]);
  expect(choices[0]?.variants.map((variant) => variant.level)).toEqual(["low", "xhigh"]);
  expect(choices[1]?.variants).toEqual([]);
});

test("a model family prefers the first configured native default in effort order, then medium", () => {
  const variants = [
    { modelId: "alpha-high", name: "Alpha (High)", isDefault: true },
    { modelId: "alpha-medium", name: "Alpha (Medium)" },
    { modelId: "alpha-low", name: "Alpha (Low)", isDefault: true },
    { modelId: "beta-high", name: "Beta (High)" },
    { modelId: "beta-medium", name: "Beta (Medium)" },
    { modelId: "gamma", name: "Gamma" },
  ];
  expect(modelChoices(variants).map(defaultVariant)).toEqual(["alpha-low", "beta-medium", "gamma"]);
});
