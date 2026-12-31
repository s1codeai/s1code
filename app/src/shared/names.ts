import { t } from "nsh/i18n";
import { joinParts } from "../i18n/format";
import { desktopText } from "../i18n/locale";
import { agentOf, environmentOf, isScratch, LOCAL, projectGroup } from "../store/session";
import type { EnvironmentKind, EnvironmentView, ProjectGroupView, ProjectView, ThreadView } from "../store/types";

export function agentName(agentId: string, envId: string): string {
  return agentOf(agentId, envId)?.name ?? agentId;
}

export function threadTitle(thread: Pick<ThreadView, "title">): string {
  return thread.title || t("thread.untitled");
}

export const chatTitleQuoted = (thread: Pick<ThreadView, "title">) => t("thread.quoted", { title: threadTitle(thread) });

const environmentNames: Record<EnvironmentKind, (env: EnvironmentView | undefined) => string> = {
  local: () => desktopText("env.local"),
  remote: (env) => env?.label || env?.advertisedLabel || t("env.remote"),
};

export function environmentName(env: EnvironmentView | undefined, envId?: string): string {
  if (!env && envId !== undefined && envId !== LOCAL) return t("env.remote");
  return environmentNames[env?.kind ?? "local"](env);
}

export function machineName(env: EnvironmentView | undefined): string {
  if (env?.kind === "local" && env.machineId && env.advertisedLabel) return env.advertisedLabel;
  return environmentName(env);
}

export const groupMachines = (group: ProjectGroupView) => joinParts(group.targets.map((project) => machineName(environmentOf(project.envId))));

const systems: Record<string, string> = { darwin: "macOS", linux: "Linux", windows: "Windows", unknown: "" };

export const systemName = (os: string) => systems[os] ?? os;

export function workspaceName(project: ProjectView | undefined): string {
  if (isScratch(project)) return t("new.noWorkspace");
  return project?.name ?? "";
}

export const groupName = (project: ProjectView | undefined) => (project && projectGroup(project)?.name) || workspaceName(project);

export function shortPath(path: string): string {
  return path.replace(/^\/(Users|home)\/[^/]+(?=\/|$)/, "~");
}

export function shortRef(ref: string): string {
  const split = ref.indexOf(":");
  const remote = split > 0 ? ref.slice(0, split) : null;
  const branch = ref.slice(split + 1).replace(/^refs\/(heads|remotes)\//, "");
  return remote ? `${remote}/${branch}` : branch;
}
