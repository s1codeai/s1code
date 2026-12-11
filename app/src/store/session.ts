import { batch, signal } from "nsh";
import { Client } from "s1-native";
import type {
  AgentView,
  ApprovalView,
  Connection,
  EnvironmentView,
  ProjectView,
  ScheduledTaskView,
  SettingsView,
  StewardSummaryView,
  ThreadRef,
  ThreadView,
} from "./types";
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

function perEnv<T>(initial: T[]) {
  const store = signal<Record<string, T[]>>({ [LOCAL]: initial });
  return {
    of: (envId: string): T[] => store()[envId] ?? [],
    all: (): T[] => Object.values(store()).flat(),
    set: (envId: string, next: T[]) => store.set({ ...store(), [envId]: next }),
    drop: (envId: string) => store.set(Object.fromEntries(Object.entries(store()).filter(([key]) => key !== envId))),
  };
}

const environmentsSignal = signal<EnvironmentView[]>(Client.environments());
const projectsByEnv = perEnv<ProjectView>(Client.projects(LOCAL));
const threadsByEnv = perEnv<ThreadView>(Client.threads(LOCAL));
const agentsByEnv = perEnv<AgentView>(Client.agents(LOCAL));
const stewardsByEnv = perEnv<StewardSummaryView>(Client.stewards(LOCAL));
const scheduledTasksByEnv = perEnv<ScheduledTaskView>(Client.scheduledTasks(LOCAL));
const projectsSignal = projectsByEnv.all;
const threadsSignal = threadsByEnv.all;
const settingsByEnv = signal<Record<string, SettingsView>>({ [LOCAL]: Client.settings(LOCAL) });
const approvalsSignal = signal<ApprovalView[]>(Client.approvals());
const catalogReadySignal = signal(false);
export const catalogReady = () => catalogReadySignal();
const sourceSignal = signal<"pending" | "live">("pending");
const seenApprovals = new Set<string>();

const connectionChanged = listeners<[envId: string, connection: Connection]>();
const threadsArrived = listeners<[]>();
const threadsChanged = listeners<[previous: ThreadView[], next: ThreadView[]]>();
const approvalsChanged = listeners<[added: ApprovalView[], removed: string[]]>();

export const onConnectionChanged = (envId: string, listener: (connection: Connection) => void) =>
  connectionChanged.add((changed, connection) => {
    if (changed === envId) listener(connection);
  });
export const onLocalConnectionChanged = (listener: (connection: Connection) => void) => onConnectionChanged(LOCAL, listener);
export const onThreadsArrived = threadsArrived.add;
export const onThreadsChanged = threadsChanged.add;
export const onApprovalsChanged = approvalsChanged.add;

export async function connect() {
  sourceSignal.set("live");
  const native = Client.canConnect();
  const expectsPrimary = native || connectWeb();
  if (native) await Client.connectLocal();
  const restored = await Client.restoreEnvironments(expectsPrimary);
  catalogReadySignal.set(restored.ok);
}

export const source = () => sourceSignal();
export const isLive = () => sourceSignal() === "live";
export const appVersion = () => Client.appVersion();
export const settingsIn = (envId: string): SettingsView => settingsByEnv()[envId] ?? Client.settings(envId);
export const settings = () => settingsIn(LOCAL);
const receiveSettings = (envId: string, next: SettingsView) => settingsByEnv.set({ ...settingsByEnv(), [envId]: next });
export const approvals = () => approvalsSignal();

export const environmentOf = (envId: string) => environmentsSignal().find((env) => env.envId === envId);
export const localEnvironment = () => environmentOf(LOCAL);
export const isOnline = (envId: string) => environmentOf(envId)?.connection === "online";
export const localOnline = () => isOnline(LOCAL);
export const environments = () => environmentsSignal();
export const remoteEnvironments = () => environmentsSignal().filter((env) => env.kind === "remote");
export function defaultEnvId(): string {
  if (localEnvironment()) return LOCAL;
  const remote = remoteEnvironments();
  return (remote.find((env) => env.connection === "online") ?? remote[0])?.envId ?? LOCAL;
}

export const agentsIn = agentsByEnv.of;
export const stewardsIn = stewardsByEnv.of;
export const agents = () => agentsIn(LOCAL);
export function agentOf(agentId: string | null | undefined, envId: string) {
  return agentsIn(envId).find((agent) => agent.agentId === agentId);
}

export const scheduledTasksIn = scheduledTasksByEnv.of;
export const scheduledTasks = scheduledTasksByEnv.all;
export function scheduledTasksForThread(thread: ThreadView): ScheduledTaskView[] {
  return scheduledTasksIn(thread.envId).filter((task) => task.threadId === thread.threadId);
}
export function projectIn(envId: string, projectId: string): ProjectView | undefined {
  return projectsByEnv.of(envId).find((project) => project.projectId === projectId);
}

export const isScratch = (project: ProjectView | undefined) => project?.kind === "scratch";
export const projectKey = (project: ProjectView) => `${project.envId}/${project.projectId}`;
export const workspaces = () => projectsSignal().filter((project) => !isScratch(project));
export function projectGroups() {
  projectsSignal();
  return Client.projectGroups();
}
export const workspacesIn = (envId: string) => projectsByEnv.of(envId).filter((project) => !isScratch(project));
export const scratchProjectIn = (envId: string) => projectsByEnv.of(envId).find((project) => isScratch(project));
export const scratchProject = () => scratchProjectIn(LOCAL);
export const scratchProjects = () => projectsSignal().filter((project) => isScratch(project));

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

function receiveThreads(envId: string, next: ThreadView[]) {
  const previous = threadsSignal();
  threadsByEnv.set(envId, next);
  threadsArrived.emit();
  if (isLive()) threadsChanged.emit(previous, threadsSignal());
}

const subscriptions = new Map<string, () => void>();

type EnvironmentHook = { start: (envId: string) => () => void; stops: Map<string, () => void> };
const environmentHooks = new Set<EnvironmentHook>();

function startHooks(envId: string) {
  for (const hook of environmentHooks) if (!hook.stops.has(envId)) hook.stops.set(envId, hook.start(envId));
}

function stopHooks(envId: string) {
  for (const hook of environmentHooks) {
    hook.stops.get(envId)?.();
    hook.stops.delete(envId);
  }
}

export function eachEnvironment(start: (envId: string) => () => void): () => void {
  const hook: EnvironmentHook = { start, stops: new Map() };
  environmentHooks.add(hook);
  for (const envId of [LOCAL, ...subscriptions.keys()]) hook.stops.set(envId, start(envId));
  return () => {
    environmentHooks.delete(hook);
    for (const stop of hook.stops.values()) stop();
  };
}

function subscribe(envId: string) {
  const stops = [
    Client.onProjects(envId, (next) => projectsByEnv.set(envId, next)),
    Client.onThreads(envId, (next) => receiveThreads(envId, next)),
    Client.onAgents(envId, (next) => agentsByEnv.set(envId, next)),
    Client.onScheduledTasks(envId, (next) => scheduledTasksByEnv.set(envId, next)),
    Client.onSettings(envId, (next) => receiveSettings(envId, next)),
    Client.listenStewards(envId, (next) => stewardsByEnv.set(envId, next)),
  ];
  receiveSettings(envId, Client.settings(envId));
  projectsByEnv.set(envId, Client.projects(envId));
  agentsByEnv.set(envId, Client.agents(envId));
  stewardsByEnv.set(envId, Client.stewards(envId));
  scheduledTasksByEnv.set(envId, Client.scheduledTasks(envId));
  receiveThreads(envId, Client.threads(envId));
  subscriptions.set(envId, () => {
    for (const stop of stops) stop();
  });
  startHooks(envId);
}

function syncSubscriptions(next: EnvironmentView[]) {
  const wanted = new Set(next.map((env) => env.envId));
  for (const env of next) if (env.envId !== LOCAL && !subscriptions.has(env.envId)) subscribe(env.envId);
  for (const [envId, stop] of subscriptions) {
    if (wanted.has(envId)) continue;
    stop();
    subscriptions.delete(envId);
    stopHooks(envId);
    batch(() => {
      projectsByEnv.drop(envId);
      agentsByEnv.drop(envId);
      stewardsByEnv.drop(envId);
      scheduledTasksByEnv.drop(envId);
      settingsByEnv.set(Object.fromEntries(Object.entries(settingsByEnv()).filter(([key]) => key !== envId)));
      const previous = threadsSignal();
      threadsByEnv.drop(envId);
      if (isLive()) threadsChanged.emit(previous, threadsSignal());
    });
  }
}

Client.onEnvironments((next) => {
  const before = new Map(environmentsSignal().map((env) => [env.envId, env.connection]));
  environmentsSignal.set(next);
  syncSubscriptions(next);
  for (const env of next) if (env.connection !== before.get(env.envId)) connectionChanged.emit(env.envId, env.connection);
});
syncSubscriptions(environmentsSignal());
Client.onProjects(LOCAL, (next) => projectsByEnv.set(LOCAL, next));
Client.onThreads(LOCAL, (next) => receiveThreads(LOCAL, next));
Client.onAgents(LOCAL, (next) => agentsByEnv.set(LOCAL, next));
Client.onScheduledTasks(LOCAL, (next) => scheduledTasksByEnv.set(LOCAL, next));
Client.onSettings(LOCAL, (next) => receiveSettings(LOCAL, next));
Client.listenStewards(LOCAL, (next) => stewardsByEnv.set(LOCAL, next));
Client.onApprovals((next) => {
  approvalsSignal.set(next);
  const current = new Set(next.map((approval) => approval.requestId));
  const added = next.filter((approval) => !seenApprovals.has(approval.requestId));
  const removed = [...seenApprovals].filter((id) => !current.has(id));
  seenApprovals.clear();
  for (const id of current) seenApprovals.add(id);
  if (isLive() && (added.length > 0 || removed.length > 0)) approvalsChanged.emit(added, removed);
});
