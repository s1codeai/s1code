import { t } from "nsh/i18n";
import { agents, type EnvironmentView } from "../../store/client";

export function agentName(agentId: string): string {
  return agents().find((agent) => agent.agentId === agentId)?.name ?? agentId;
}

export function environmentName(env: EnvironmentView | undefined): string {
  if (!env || env.kind === "local") return t("env.local");
  return env.name;
}

export function shortPath(path: string): string {
  return path.replace(/^\/(Users|home)\/[^/]+(?=\/|$)/, "~");
}
