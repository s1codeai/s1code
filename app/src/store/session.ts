import { signal } from "nsh";
import { Client } from "s1-native";
import type { AgentView, ApprovalView, Connection, EnvironmentView, ProjectView, SettingsView, ThreadRef, ThreadView } from "./types";
import { connectWeb } from "./web";

export const LOCAL = "local";
export const NO_WORKSPACE = "scratch";

function listeners<A extends unknown[]>() {
  const all = new Set<(...args: A) => void>();
  return {
    emit(...args: A) {
      for (const listener of all) listener(...args);
    },
    add(listener: (...args: A) => void): () => void {
      all.add(listener);
      return () => {
        all.delete(listener);
      };
    },
  };
}

const environmentsSignal = signal<EnvironmentView[]>(Client.environments());
const projectsSignal = signal<ProjectView[]>(Client.projects(LOCAL));
const threadsSignal = signal<ThreadView[]>(Client.threads(LOCAL));
const agentsSignal = signal<AgentView[]>(Client.agents(LOCAL));
const settingsSignal = signal<SettingsView>(Client.settings(LOCAL));
const approvalsSignal = signal<ApprovalView[]>(Client.approvals());
const sourceSignal = signal<"pending" | "live">("pending");
const seenApprovals = new Set<string>();

const connectionChanged = listeners<[connection: Connection]>();
const threadsArrived = listeners<[]>();
const threadsChanged = listeners<[previous: ThreadView[], next: ThreadView[]]>();
const approvalsChanged = listeners<[added: ApprovalView[], removed: string[]]>();

export const onLocalConnectionChanged = connectionChanged.add;
export const onThreadsArrived = threadsArrived.add;
export const onThreadsChanged = threadsChanged.add;
export const onApprovalsChanged = approvalsChanged.add;

export async function connect() {
  sourceSignal.set("live");
  if (Client.canConnect()) await Client.connectLocal();
  else connectWeb();
}

export const source = () => sourceSignal();
export const isLive = () => sourceSignal() === "live";
export const appVersion = () => Client.appVersion();
export const settings = () => settingsSignal();
export const approvals = () => approvalsSignal();

export const environmentOf = (envId: string) => environmentsSignal().find((env) => env.envId === envId);
export const localEnvironment = () => environmentOf(LOCAL);
export const isOnline = (envId: string) => environmentOf(envId)?.connection === "online";
export const localOnline = () => isOnline(LOCAL);

export const agents = () => agentsSignal();
export const agentOf = (agentId: string | null | undefined) => agentsSignal().find((agent) => agent.agentId === agentId);

export const isScratch = (project: ProjectView | undefined) => project?.kind === "scratch";
export const workspaces = () => projectsSignal().filter((project) => !isScratch(project));
export const scratchProject = () => projectsSignal().find((project) => isScratch(project));

export const allThreads = () => threadsSignal();
export const threads = () => threadsSignal().filter((thread) => !thread.archived);
export const archivedThreads = () => threadsSignal().filter((thread) => thread.archived);

export function threadOf(threadId: string, envId?: string): ThreadView | undefined {
  return threadsSignal().find((thread) => thread.threadId === threadId && (envId === undefined || thread.envId === envId));
}

export function projectOf(thread: ThreadView | undefined): ProjectView | undefined {
  if (!thread) return undefined;
  return projectsSignal().find((project) => project.projectId === thread.projectId && project.envId === thread.envId);
}

export function rootOf(thread: ThreadView | undefined): string | undefined {
  return thread?.worktreePath ?? projectOf(thread)?.workspaceRoot;
}

export function absolutePath(thread: ThreadView | undefined, path: string): string {
  const root = rootOf(thread);
  return root ? `${root}/${path}` : path;
}

export const threadKey = (thread: ThreadView) => `${thread.envId}/${thread.threadId}`;

export const hasApproval = (thread: ThreadRef) =>
  approvalsSignal().some((approval) => approval.threadId === thread.threadId && approval.envId === thread.envId);

export function isScratchThread(thread: ThreadView | undefined): boolean {
  return isScratch(projectOf(thread));
}

export function allThreadsOf(project: ProjectView): ThreadView[] {
  return threadsSignal().filter((thread) => thread.projectId === project.projectId && thread.envId === project.envId);
}

export function descendantsOf(threadId: string, envId?: string): ThreadView[] {
  const all = threadsSignal();
  const found: ThreadView[] = [];
  const queue = [threadId];
  const seen = new Set(queue);
  while (queue.length > 0) {
    const parent = queue.shift();
    for (const thread of all) {
      if (thread.parentThreadId !== parent || seen.has(thread.threadId)) continue;
      if (envId !== undefined && thread.envId !== envId) continue;
      seen.add(thread.threadId);
      found.push(thread);
      queue.push(thread.threadId);
    }
  }
  return found;
}

export function approvalsFor(threadId: string | null): ApprovalView[] {
  if (!threadId) return [];
  const own = threadOf(threadId);
  const family = new Set([threadId, ...descendantsOf(threadId, own?.envId).map((thread) => thread.threadId)]);
  return approvalsSignal().filter((approval) => family.has(approval.threadId) && (own === undefined || approval.envId === own.envId));
}

Client.onEnvironments((next) => {
  const before = localEnvironment()?.connection;
  environmentsSignal.set(next);
  const after = localEnvironment()?.connection;
  if (after !== undefined && after !== before) connectionChanged.emit(after);
});
Client.onProjects(LOCAL, (next) => projectsSignal.set(next));
Client.onThreads(LOCAL, (next) => {
  const previous = threadsSignal();
  threadsSignal.set(next);
  threadsArrived.emit();
  if (isLive()) threadsChanged.emit(previous, next);
});
Client.onAgents(LOCAL, (next) => agentsSignal.set(next));
Client.onSettings(LOCAL, (next) => settingsSignal.set(next));
Client.onApprovals((next) => {
  approvalsSignal.set(next);
  const current = new Set(next.map((approval) => approval.requestId));
  const added = next.filter((approval) => !seenApprovals.has(approval.requestId));
  const removed = [...seenApprovals].filter((id) => !current.has(id));
  seenApprovals.clear();
  for (const id of current) seenApprovals.add(id);
  if (isLive() && (added.length > 0 || removed.length > 0)) approvalsChanged.emit(added, removed);
});
