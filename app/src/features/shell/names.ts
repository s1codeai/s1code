import { t } from "nsh/i18n";
import { agents, isScratch, type EnvironmentKind, type EnvironmentView, type ProjectView } from "../../store/client";

export function agentName(agentId: string): string {
  return agents().find((agent) => agent.agentId === agentId)?.name ?? agentId;
}

const environmentNames: Record<EnvironmentKind, () => string> = {
  local: () => t("env.local"),
};

export function environmentName(env: EnvironmentView | undefined): string {
  return environmentNames[env?.kind ?? "local"]();
}

export function workspaceName(project: ProjectView | undefined): string {
  if (isScratch(project)) return t("new.noWorkspace");
  return project?.name ?? "";
}

export function shortPath(path: string): string {
  return path.replace(/^\/(Users|home)\/[^/]+(?=\/|$)/, "~");
}

export function shortRef(ref: string): string {
  const split = ref.indexOf(":");
  const remote = split > 0 ? ref.slice(0, split) : null;
  const branch = ref.slice(split + 1).replace(/^refs\/(heads|remotes)\//, "");
  return remote ? `${remote}/${branch}` : branch;
}
