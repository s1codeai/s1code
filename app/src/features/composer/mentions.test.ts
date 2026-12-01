import { expect, test } from "nsh/test";
import { logoColor, modelSuggestions, threadSuggestions } from "./mentions";

const agents = [
  {
    agentId: "claude",
    name: "Claude Code",
    kind: "claude",
    enabled: true,
    models: [
      { modelId: "claude-opus-5-5", name: "Opus 5.5", hidden: false },
      { modelId: "claude-haiku-5-5", name: "Haiku 5.5", hidden: false },
    ],
  },
  {
    agentId: "codex",
    name: "Codex",
    kind: "codex",
    enabled: true,
    models: [{ modelId: "gpt-6-luna", name: "GPT-6 Luna", hidden: false }],
  },
];

test("model suggestions follow the T3 prefix rules", async () => {
  expect(modelSuggestions(agents, "o")).toEqual([]);
  expect(modelSuggestions(agents, "opus").map((entry) => entry.token)).toEqual(["model:claude/claude-opus-5-5"]);
  expect(modelSuggestions(agents, "codex:gpt").map((entry) => entry.token)).toEqual(["model:codex/gpt-6-luna"]);
  expect(modelSuggestions(agents, "claude").length).toBe(2);
});

test("thread suggestions carry a clean context link", async () => {
  const [thread] = threadSuggestions([{ threadId: "thr_A", title: "Auth [fix]" }], "auth");
  expect(thread?.token).toBe("[Auth fix](s1-context://v1/thread/thr_A)");
  expect(logoColor("claude")).toBe("#d97757");
  expect(logoColor("codex")).toBe(null);
});
