import { t } from "nsh/i18n";
import { agentSettings } from "../../../store/settings";
import type { AgentKind, AgentSettingsView, AgentView } from "../../../store/types";
import { driverName, emptyRuntime, type RuntimeValues } from "./runtime";

export type Draft = { name: string; separate: boolean; runtime: RuntimeValues; env: AgentSettingsView["env"] };

export const separateLabel: Partial<Record<AgentKind, () => string>> = {
  claude: () => t("settings.provider.anotherClaude"),
  codex: () => t("settings.provider.anotherCodex"),
  grok: () => t("settings.provider.anotherGrok"),
  dsh: () => t("settings.provider.anotherDeepSeek"),
  pi: () => t("settings.provider.anotherPi"),
  opencode: () => t("settings.provider.anotherOpenCode"),
};

export const separateHint: Partial<Record<AgentKind, () => string>> = {
  claude: () => t("settings.agents.ownFolder"),
  codex: () => t("settings.provider.anotherCodexHint"),
  grok: () => t("settings.agents.ownFolder"),
  dsh: () => t("settings.agents.ownFolder"),
  pi: () => t("settings.agents.ownFolder"),
  opencode: () => t("settings.agents.ownFolder"),
};

export const takesApiKey = (kind: AgentKind) => kind === "claude" || kind === "codex";

export function runtimeFor(id: string, kind: AgentKind, draft: Draft): RuntimeValues {
  if (!draft.separate) return draft.runtime;
  const path = `~/.${kind}-s1/${id}`;
  return kind === "codex" ? { ...draft.runtime, shadowHomePath: path } : { ...draft.runtime, homeDir: path };
}

export function sameSetup(name: string, existing: AgentView | undefined, envId: string): Draft {
  const config = existing && existing.kind !== "acp" ? agentSettings(existing.agentId, envId) : undefined;
  return {
    name,
    separate: false,
    runtime: config ? { ...emptyRuntime, binaryPath: config.binaryPath, homeDir: config.homeDir, shadowHomePath: config.shadowHomePath } : emptyRuntime,
    env: config?.env ?? [],
  };
}

export function separateSetup(name: string, existing: AgentView | undefined, envId: string): Draft {
  const same = sameSetup(name, existing, envId);
  const sharedHome = existing?.kind === "codex" ? same.env.find(({ key }) => key === "CODEX_HOME")?.value || same.runtime.homeDir : "";
  return { name, separate: true, runtime: { ...same.runtime, homeDir: sharedHome, shadowHomePath: "" }, env: [] };
}

function idBase(driver: AgentKind, name: string): string {
  const slug = name.trim().toLowerCase().replace(/[^a-z0-9]+/g, "_").replace(/^_+|_+$/g, "").slice(0, 48);
  if (!slug || name === driverName(driver)) return driver;
  return slug === driver || slug.startsWith(`${driver}_`) ? slug : `${driver}_${slug}`;
}

export function suggestedId(driver: AgentKind, name: string, taken: (id: string) => boolean): string {
  const base = idBase(driver, name);
  let candidate = base;
  for (let index = 2; taken(candidate); index++) candidate = `${base}_${index}`;
  return candidate;
}
