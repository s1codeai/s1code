import { expect, test } from "nsh/test";
import { modelChoices } from "./modelChoices";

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
