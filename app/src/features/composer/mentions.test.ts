import { expect, test } from "nsh/test";
import { machineSuggestions, modelSuggestions, pathMayMatch, pathSuggestion, sideQuestion, slashSuggestions, threadSuggestions, type SlashInput } from "./mentions";

const agents = [
  {
    agentId: "claude",
    name: "Claude Code",
    kind: "claude",
    enabled: true,
    models: [
      { modelId: "claude-opus-5-5", name: "Claude Opus 5.5", hidden: false },
      { modelId: "claude-haiku-5-5", name: "Claude Haiku 5.5", hidden: false },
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

test("model suggestions match the start of an agent or a model", async () => {
  expect(modelSuggestions(agents, "").length).toBe(3);
  expect(modelSuggestions(agents, "o")).toEqual([]);
  expect(modelSuggestions(agents, "opus").map((entry) => entry.token)).toEqual(["model:claude/claude-opus-5-5"]);
  expect(modelSuggestions(agents, "codex:gpt").map((entry) => entry.token)).toEqual(["model:codex/gpt-6-luna"]);
  expect(modelSuggestions(agents, "claude").length).toBe(2);
});

test("model suggestions merge reasoning variants into one family entry", async () => {
  const gemini = [{
    agentId: "agy",
    name: "Gemini",
    kind: "agy",
    enabled: true,
    models: [
      { modelId: "gemini-4-neon-high", name: "Gemini 4 Neon (High)", hidden: false },
      { modelId: "gemini-4-neon-medium", name: "Gemini 4 Neon (Medium)", hidden: false },
      { modelId: "gemini-4-neon-low", name: "Gemini 4 Neon (Low)", hidden: false },
    ],
  }];
  expect(modelSuggestions(gemini, "neon").map((entry) => [entry.label, entry.token])).toEqual([
    ["Gemini 4 Neon", "model:agy/gemini-4-neon-medium"],
  ]);
});

test("skills show their name and keep the provider invocation intact", () => {
  for (const invoke of ["/review", "$review"]) {
    const [skill] = slashSuggestions({ query: "rev", atStart: true, builtins: [], commands: [], skills: [{ name: "review", invoke }] });
    expect([skill?.label, skill?.token]).toEqual(["review", invoke]);
  }
});

test("thread suggestions carry a clean context link", async () => {
  const [thread] = threadSuggestions([{ threadId: "thr_A", title: "Auth [fix]", envId: "local" }], "local", "auth", () => "repo");
  expect(thread?.token).toBe("[Auth fix](s1-context://v1/thread/thr_A)");
  expect(thread?.detail).toBe("repo");
  expect(threadSuggestions([{ threadId: "thr_B", title: "Loose", envId: "local" }], "local", "", () => undefined)[0]?.detail).toBe("");
  const departed = { threadId: "thr_first", title: "Build", envId: "local", handoff: { phase: "moved" as const } };
  expect(threadSuggestions([departed], "local", "build", () => undefined)).toEqual([]);
});

test("mentions resolve workspaces only for the first five results from the active environment", () => {
  const rows = Array.from({ length: 10 }, (_, i) => ({ envId: i === 0 ? "remote" : "local", threadId: String(i), title: i === 1 ? "Other" : "Parser" }));
  const resolved: string[] = [];
  const matches = threadSuggestions(rows, "local", " PARSE ", (thread) => {
    resolved.push(thread.threadId);
    return thread.threadId;
  }, "2");
  expect(resolved).toEqual(["3", "4", "5", "6", "7"]);
  expect(matches.map((item) => item.detail)).toEqual(resolved);
});

test("file choices preserve spaces and delimiters in workspace paths", async () => {
  expect(pathSuggestion("src/a (b).ts").token).toBe("[a (b).ts](./src/a%20%28b%29.ts)");
  expect(pathSuggestion("docs/[x].md").label).toBe("[x].md");
});

test("paths already found stay while they can still match what is typed", () => {
  const typed = (query: string) => ["src/main.rs", "docs/Menu.md"].filter((path) => pathMayMatch(query, path));
  expect(typed("")).toEqual(["src/main.rs", "docs/Menu.md"]);
  expect(typed(" M")).toEqual(["src/main.rs", "docs/Menu.md"]);
  expect(typed("men")).toEqual(["docs/Menu.md"]);
  expect(typed("mens")).toEqual([]);
});

const slash: SlashInput = {
  query: "",
  atStart: true,
  builtins: [
    { name: "model", detail: "Switch the model", token: "" },
    { name: "side", detail: "Ask in a side chat", token: "/side", atStartOnly: true },
  ],
  commands: [
    { name: "compact", description: "Summarize the conversation" },
    { name: "model", description: "Provider model command" },
    { name: "review", description: "Provider review command" },
    { name: "init", hint: "<path>" },
  ],
  skills: [
    { name: "review", description: "Review the working tree", invoke: "/review" },
    { name: "pdf-tools", description: "Fill forms", invoke: "$pdf-tools" },
  ],
};

test("slash suggestions list built-ins, provider commands and skills in that order", async () => {
  expect(slashSuggestions(slash).map((entry) => entry.key)).toEqual([
    "command-model",
    "command-side",
    "provider-compact",
    "provider-init",
    "skill-pdf-tools",
    "skill-review",
  ]);
  const init = slashSuggestions(slash).find((entry) => entry.key === "provider-init");
  expect(init?.detail).toBe("<path>");
  expect(init?.token).toBe("/init");
  expect(slashSuggestions(slash).find((entry) => entry.key === "skill-pdf-tools")?.token).toBe("$pdf-tools");
});

test("slash suggestions rank names before descriptions and keep mid-message choices narrow", async () => {
  expect(slashSuggestions({ ...slash, query: "re" }).map((entry) => entry.key)).toEqual(["skill-review"]);
  expect(slashSuggestions({ ...slash, query: "tools" }).map((entry) => entry.key)).toEqual(["skill-pdf-tools"]);
  expect(slashSuggestions({ ...slash, query: "summ" }).map((entry) => entry.key)).toEqual(["provider-compact"]);
  expect(slashSuggestions({ ...slash, query: "cpt" }).map((entry) => entry.key)).toEqual(["provider-compact"]);
  expect(slashSuggestions({ ...slash, atStart: false }).map((entry) => entry.key)).toEqual(["command-model", "skill-pdf-tools", "skill-review"]);
});


test("side chat commands match a whole leading token and keep the prompt intact", () => {
  for (const command of ["/sidechat", "/btw", "/side", "/SideChat"]) {
    expect(sideQuestion(command)).toBe("");
    expect(sideQuestion(`  ${command} first line\n  second  `)).toBe("first line\n  second");
  }
  for (const text of ["use /btw", "/sidechats", "/side/file", "`/sidechat`"]) expect(sideQuestion(text)).toBe(null);
});

test("machine mentions expose only identity, and a linked thread keeps its remote origin", () => {
  const id = "00000000-0000-4000-8000-000000000012";
  const linked = new Map([[id, "Build host"]]);
  const matches = machineSuggestions([{ envId: id, label: "Build [Linux]" }], linked, "build", String);
  expect(matches.map((item) => item.token)).toEqual([`[Build Linux](s1-context://v1/environment/${id})`]);
  const laptops = new Map([[id, "Work MacBook Pro"], ["another", "Home MacBook Pro"]]);
  for (const query of ["mbp", "MacBookPro", "macbook pro"]) {
    const machines = machineSuggestions([{ envId: id, label: "Build host" }], laptops, query, String);
    expect(machines.map((item) => item.label)).toEqual(["Build host", "Home MacBook Pro"]);
  }
  const mixed = machineSuggestions([{ envId: "no-access", label: "Mac mini" }, { envId: id, label: "MacBook" }], linked, "mac", String);
  expect(mixed.map((item) => item.label)).toEqual(["MacBook", "Mac mini"]);
  const rows = [{ threadId: "thr_A", title: "Live", envId: id }, { threadId: "thr_B", title: "Hidden", envId: "other" }];
  const threads = threadSuggestions(rows, "local", "", () => "repo", undefined, linked);
  expect(threads.map((item) => item.token)).toEqual([`[Live](s1-context://v1/thread/${id}_thr_A)`]);
  expect(threads[0]?.detail).toBe("Build host · repo");
});
