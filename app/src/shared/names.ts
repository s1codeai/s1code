import { t } from "nsh/i18n";
import { agentOf, isScratch } from "../store/session";
import type { EnvironmentKind, EnvironmentView, ProjectView, ThreadView } from "../store/types";

export function agentName(agentId: string): string {
  return agentOf(agentId)?.name ?? agentId;
}

export function threadTitle(thread: Pick<ThreadView, "title">): string {
  return thread.title || t("thread.untitled");
}

const environmentNames: Record<EnvironmentKind, (env: EnvironmentView | undefined) => string> = {
  local: () => t("env.local"),
  remote: (env) => env?.label || env?.envId || t("env.remote"),
};

export function environmentName(env: EnvironmentView | undefined): string {
  return environmentNames[env?.kind ?? "local"](env);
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
