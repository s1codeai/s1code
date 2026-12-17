import { computed, context, resource } from "nsh";
import { isOnline, threadOf } from "../../store/session";
import type { ProjectView } from "../../store/types";
import { sideCommands } from "./mentions";
import { workspaceCatalog } from "../../store/workbench";
import type { InvocationKind, Invocations } from "./richDraft";

type CatalogTarget = { project?: ProjectView; threadId?: string | null; agentId?: string };

export function composerCatalog(target: () => CatalogTarget | undefined) {
  const key = computed(() => {
    const { project, threadId, agentId } = target() ?? {};
    if (!project || !agentId || !isOnline(project.envId)) return null;
    const thread = threadId ? threadOf(threadId, project.envId) : undefined;
    if (threadId && (!thread || thread.worktreeRemoved || thread.worktreeSetup)) return null;
    return JSON.stringify([project.envId, project.projectId, thread?.worktreePath ?? project.workspaceRoot, agentId]);
  });
  const load = resource(key, async (request) => {
    const { project, threadId, agentId } = target() ?? {};
    if (!project || !agentId) return undefined;
    return { request, view: await workspaceCatalog(project, threadId ?? null, agentId) };
  });
  const view = computed(() => {
    const current = load();
    return load.state() === "ready" && current?.request === key() && !current.view.error ? current.view : null;
  });
  const invocations = computed<Invocations>(() => {
    const names = new Map<string, InvocationKind>();
    for (const command of view()?.commands ?? []) names.set("/" + command.name, "command");
    for (const skill of view()?.skills ?? []) names.set(skill.invoke, "skill");
    for (const token of [...sideCommands, "/compact"]) names.set(token, "command");
    return names;
  });
  return { view, loading: load.loading, invocations };
}

export const ThreadCatalog = context<ReturnType<typeof composerCatalog> | null>(null);
