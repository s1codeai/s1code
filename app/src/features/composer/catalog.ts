import { computed, context, untracked } from "nsh";
import { snapshotResource } from "../../lib/snapshot";
import { isOnline, threadOf } from "../../store/session";
import type { ProjectView, WorkspaceCatalogView } from "../../store/types";
import { sideCommands } from "./mentions";
import { recentWorkspaceCatalog, workspaceCatalog } from "../../store/workbench";
import type { InvocationKind, Invocations } from "./richDraft";

type CatalogTarget = { project?: ProjectView; threadId?: string | null; agentId?: string };

export function composerCatalog(target: () => CatalogTarget | undefined) {
  const key = computed(() => {
    const { project, threadId, agentId } = target() ?? {};
    if (!project || !agentId) return null;
    const thread = threadId ? threadOf(threadId, project.envId) : undefined;
    if (threadId && (!thread || thread.worktreeRemoved || thread.worktreeSetup)) return null;
    return JSON.stringify([project.envId, project.projectId, thread?.worktreePath ?? project.workspaceRoot, agentId]);
  });
  const peek = () => untracked(() => {
    const { project, threadId, agentId } = target() ?? {};
    return project && agentId ? recentWorkspaceCatalog(project, threadId ?? null, agentId) : null;
  });
  const load = async () => {
    const { project, threadId, agentId } = target() ?? {};
    if (!project || !agentId) return null;
    const read = await workspaceCatalog(project, threadId ?? null, agentId);
    if (read.error) throw new Error(read.error);
    return read;
  };
  const online = () => {
    const project = target()?.project;
    return project !== undefined && isOnline(project.envId);
  };
  const read = snapshotResource<WorkspaceCatalogView | null>(key, peek, load, { online });
  const view = computed(() => read() ?? null);
  const invocations = computed<Invocations>(() => {
    const names = new Map<string, InvocationKind>();
    for (const command of view()?.commands ?? []) names.set("/" + command.name, "command");
    for (const skill of view()?.skills ?? []) names.set(skill.invoke, "skill");
    for (const token of [...sideCommands, "/compact"]) names.set(token, "command");
    return names;
  });
  return { view, loading: read.loading, invocations };
}

export const ThreadCatalog = context<ReturnType<typeof composerCatalog> | null>(null);
