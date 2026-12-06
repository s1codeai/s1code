import { expect, test } from "nsh/test";
import { modelChoices, modelMatchRank } from "./modelChoices";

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
