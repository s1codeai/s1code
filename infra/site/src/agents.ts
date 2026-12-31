import type { Car } from "./track.ts";
import type { Translate } from "./ui.ts";

export const AGENTS = {
  claude: {
    logo: "claude",
    name: "Claude Code",
    color: "#d97757",
    ink: "#1f0d07",
    command: "claude",
  },
  codex: {
    logo: "openai",
    name: "Codex",
    color: "var(--codex)",
    ink: "var(--codex-ink)",
    command: "codex app-server",
  },
  gemini: {
    logo: "gemini-mono",
    name: "Gemini",
    color: "#2a6af2",
    ink: "#fff",
    command: "agy acp",
  },
  grok: {
    logo: "grok",
    name: "Grok Build",
    color: "#a9b0bb",
    ink: "#101214",
    command: "grok agent stdio",
  },
  deepseek: {
    logo: "deepseek",
    name: "DeepSeek Harness",
    color: "#6a5bff",
    ink: "#fff",
    command: "dsh --profile acp",
  },
  pi: { logo: "pi-mono", name: "pi", color: "#2fbf7a", ink: "#04210f", command: "pi --mode rpc" },
  opencode: {
    logo: "opencode",
    name: "OpenCode",
    color: "#f5c22e",
    ink: "#241c00",
    command: "opencode serve",
  },
} as const;

export type Agent = keyof typeof AGENTS;

export const tasks = (t: Translate): Record<Agent, string> => ({
  claude: t("Fix the reconnect race", "修好断线重连"),
  codex: t("Write a failing test", "写一个能复现的测试"),
  gemini: t("Review the diff", "审一遍改动"),
  opencode: t("Update the docs", "更新文档"),
  deepseek: t("Trim the logs", "精简日志"),
  pi: t("Bump the version", "升版本号"),
  grok: t("Profile the startup", "分析启动耗时"),
});

const car = (agent: Agent, lane: number, size: number, at: number, text: string): Car => {
  const { color, ink, logo } = AGENTS[agent];
  return { lane, size, at, color, ink, logo, text };
};

export const grid = (text: Record<Agent, string>): Car[] => [
  car("claude", 0, 122, 236, text.claude),
  car("codex", 1, 104, 512, text.codex),
  car("gemini", 2, 92, 196, text.gemini),
  car("opencode", 3, 100, 410, text.opencode),
  car("deepseek", 0, 90, 690, text.deepseek),
  car("pi", 2, 92, 905, text.pi),
  car("grok", 3, 102, 574, text.grok),
];

export const crew = (you: string, position: number): Car[] => [
  { lane: 1, size: 118, at: 118 + position, color: "var(--f1)", ink: "var(--on)", text: you },
  car("claude", 0, 94, 94 + position * 0.8, AGENTS.claude.name),
  car("gemini", 2, 74, 74 + position * 0.93, AGENTS.gemini.name),
  car("opencode", 3, 88, 88 + position * 0.7, AGENTS.opencode.name),
];
export const PACE = [1, 0.8, 0.93, 0.7] as const;
