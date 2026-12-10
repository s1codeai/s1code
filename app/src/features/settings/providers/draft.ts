import { t } from "nsh/i18n";
import { agentSettings } from "../../../store/settings";
import { settingsTarget as env } from "../../environments/target";
import type { AgentKind, AgentSettingsView, AgentView } from "../../../store/types";
import { driverName, emptyRuntime, type RuntimeValues } from "./runtime";

export type Draft = { accountId: string | null; idOverride: string | null; name: string; another: boolean; runtime: RuntimeValues; env: AgentSettingsView["env"] };

export const accountLabel: Partial<Record<AgentKind, () => string>> = {
  claude: () => t("settings.provider.anotherClaude"),
  codex: () => t("settings.provider.anotherCodex"),
  dsh: () => t("settings.provider.anotherDeepSeek"),
  pi: () => t("settings.provider.anotherPi"),
  opencode: () => t("settings.provider.anotherOpenCode"),
};

export function accountHint(kind: AgentKind): string {
  if (kind === "codex") return t("settings.provider.anotherCodexHint");
  return kind === "claude" ? t("settings.provider.claudeAccountHint") : "";
}

export function runtimeFor(id: string, kind: AgentKind, draft: Draft): RuntimeValues {
  if (!draft.another) return draft.runtime;
  const path = `~/.${kind}-s1/${id}`;
  return kind === "codex"
    ? { ...draft.runtime, shadowHomePath: draft.runtime.shadowHomePath || path }
    : { ...draft.runtime, homeDir: draft.runtime.homeDir || path };
}

export function defaultDraft(kind: AgentKind, existing?: AgentView): Draft {
  const config = existing && kind !== "acp" ? agentSettings(existing.agentId, env()) : undefined;
  return {
    accountId: existing?.agentId ?? null,
    idOverride: null,
    name: driverName(kind),
    another: false,
    runtime: config ? { ...emptyRuntime, binaryPath: config.binaryPath, homeDir: config.homeDir, shadowHomePath: config.shadowHomePath } : emptyRuntime,
    env: config?.env ?? [],
  };
}

export function anotherAccountHome(kind: AgentKind, another: boolean, existing: Draft): string {
  if (!another) return existing.runtime.homeDir;
  if (kind !== "codex") return "";
  return existing.env.find(({ key }) => key === "CODEX_HOME")?.value || existing.runtime.homeDir;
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
