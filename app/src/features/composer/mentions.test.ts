import { expect, test } from "nsh/test";
import { activeMention, insertSuggestion, logoColor, modelSuggestions, modelTokens, removeToken, threadSuggestions } from "./mentions";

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

test("an @ before the caret opens a mention only at a word start", async () => {
  expect(activeMention("ask @op", 7)).toEqual({ start: 4, end: 7, query: "op" });
  expect(activeMention("mail a@b", 8)).toBe(null);
  expect(activeMention("@x y", 4)).toBe(null);
});

test("model suggestions follow the T3 prefix rules", async () => {
  expect(modelSuggestions(agents, "o")).toEqual([]);
  expect(modelSuggestions(agents, "opus").map((entry) => entry.token)).toEqual(["model:claude/claude-opus-5-5"]);
  expect(modelSuggestions(agents, "codex:gpt").map((entry) => entry.token)).toEqual(["model:codex/gpt-6-luna"]);
  expect(modelSuggestions(agents, "claude").length).toBe(2);
});

test("choosing a suggestion inserts its token and a space", async () => {
  const text = "please ask @opus now";
  const mention = activeMention(text, 16)!;
  const [opus] = modelSuggestions(agents, mention.query);
  expect(insertSuggestion(text, mention, opus)).toEqual({ text: "please ask model:claude/claude-opus-5-5 now", caret: 40 });
  const [thread] = threadSuggestions([{ threadId: "thr_A", title: "Auth [fix]" }], "auth");
  expect(thread.token).toBe("[Auth fix](s1-context://v1/thread/thr_A)");
});

test("model tokens are found and removed", async () => {
  const text = "use model:codex/gpt-6-luna for this";
  const [token] = modelTokens(text);
  expect(token.instanceId).toBe("codex");
  expect(token.model).toBe("gpt-6-luna");
  expect(removeToken(text, token)).toBe("use for this");
  expect(logoColor("claude")).toBe("#d97757");
  expect(logoColor("codex")).toBe(null);
});
