import { firstBy, groupBy } from "../lib/collections";
import { batch, computed, signal } from "nsh";
import { Client } from "s1-native";
import type { AgentView, ApprovalView, Connection, ConnectionPermissionsView, EnvironmentView, ProjectView, SettingsView, ThreadListUpdate, ThreadRef, ThreadView } from "./types";
import { later } from "../lib/timers";
import { recovering, recoveryTracker } from "./recovery";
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
    of(envId: string): T[] {
      const entries = store()[envId];
      return Array.isArray(entries) ? entries : [];
    },
    all: computed(() => {
      const environments = Object.values(store());
      return environments.length === 1 ? environments[0] ?? [] : environments.flat();
    }),
    set: (envId: string, next: T[]) => store.set({ ...store(), [envId]: next }),
    drop: (envId: string) => store.set(Object.fromEntries(Object.entries(store()).filter(([key]) => key !== envId))),
  };
}

const environmentsSignal = signal<EnvironmentView[]>(Client.environments());
const projectsByEnv = perEnv<ProjectView>(Client.projects(LOCAL));
const threadsByEnv = perEnv<ThreadView>(Client.threads(LOCAL));
const agentsByEnv = perEnv<AgentView>(Client.agents(LOCAL));
const projectsSignal = projectsByEnv.all;
const threadsSignal = threadsByEnv.all;
const settingsByEnv = signal<Record<string, SettingsView>>({ [LOCAL]: Client.settings(LOCAL) });
const approvalsSignal = signal<ApprovalView[]>(Client.approvals());
const catalogReadySignal = signal(false);
export const catalogReady = () => catalogReadySignal();
const restoring = signal(true);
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
  batch(() => {
    catalogReadySignal.set(restored.ok);
    restoring.set(false);
  });
}

export const source = () => sourceSignal();
export const isLive = () => sourceSignal() === "live";
export const appVersion = () => Client.appVersion();
export const settingsIn = (envId: string): SettingsView => settingsByEnv()[envId] ?? Client.settings(envId);
export const settings = () => settingsIn(LOCAL);
const receiveSettings = (envId: string, next: SettingsView) => settingsByEnv.set({ ...settingsByEnv(), [envId]: next });
export const approvals = () => approvalsSignal();

const recovery = recoveryTracker(later);

const environmentsById = computed(() => firstBy(environmentsSignal(), env => env.envId));
export const environmentOf = (envId: string) => environmentsById().get(envId);
export const isInterrupted = (envId: string) => recovery.interrupted(envId, environmentOf(envId)?.connection);
export const isResuming = (envId: string) => !isOnline(envId) && !isInterrupted(envId);
const unmet = (envId: string) => {
  const env = environmentOf(envId);
  return recovery.unanswered(envId, env?.connection, Boolean(env?.failure));
};
export const unanswered = (envId?: string) => envId === undefined
  ? (isLive() && restoring()) || environments().some((env) => unmet(env.envId))
  : unmet(envId);
export const localEnvironment = () => environmentOf(LOCAL);
export const hostKey = (envId: string) => localEnvironment()?.machineId === envId ? LOCAL : envId;
export const isOnline = (envId: string) => environmentOf(envId)?.connection === "online";
type Permission = Exclude<keyof ConnectionPermissionsView, "level" | "hostBrowser">;
export const allows = (env: EnvironmentView | undefined, permission: Permission): boolean =>
  env?.connection === "online" && (env.kind === "local" || env.permissions?.[permission] === true);
export const hasPermission = (envId: string, permission: Permission) => allows(environmentOf(envId), permission);
export function canSend(envId: string): boolean {
  const connection = environmentOf(envId)?.connection;
  return connection === "online" || (connection !== undefined && recovering[connection]);
}
export const canManageLinks = (thread: ThreadRef & { archived: boolean }) =>
  !thread.archived && isOnline(thread.envId) && environmentOf(thread.envId)?.manageLinks === true;
export const canWriteSourceControlIn = (envId: string) =>
  isOnline(envId) && environmentOf(envId)?.sourceControlWrite === true;
export const canWriteSourceControl = (thread: ThreadRef & { archived: boolean }) =>
  !thread.archived && canWriteSourceControlIn(thread.envId);
export const localOnline = () => isOnline(LOCAL);
export const environments = () => environmentsSignal();
export const remoteEnvironments = computed(() => environmentsSignal().filter(env => env.kind === "remote"));
export function defaultEnvId(): string {
  if (localEnvironment()) return LOCAL;
  const remote = remoteEnvironments();
  return (remote.find((env) => env.connection === "online") ?? remote[0])?.envId ?? LOCAL;
}

export const agentsIn = agentsByEnv.of;
export const agents = () => agentsIn(LOCAL);
export function agentOf(agentId: string | null | undefined, envId: string) {
  return agentsIn(envId).find((agent) => agent.agentId === agentId);
}

export const lacksAgent = (envId: string) => {
  const agents = agentsIn(envId);
  return agents.length > 0 && !agents.some((agent) => agent.available || agent.status === "checking");
};

export function workEnvId(): string {
  const usual = defaultEnvId();
  if (!lacksAgent(usual)) return usual;
  const capable = remoteEnvironments().find(({ envId }) =>
    isOnline(envId) && hasPermission(envId, "operate") && agentsIn(envId).some((agent) => agent.available));
  return capable?.envId ?? usual;
}

export const isScratch = (project: ProjectView | undefined) => project?.kind === "scratch";
export const projectKey = (project: Pick<ProjectView, "envId" | "projectId">) => `${project.envId}/${project.projectId}`;
const projectsByKey = computed(() => new Map(projectsSignal().map((project) => [projectKey(project), project])));
export const workspaces = computed(() => projectsSignal().filter((project) => !isScratch(project)));
export const projectGroups = computed(() => {
  projectsSignal();
  return Client.projectGroups();
});
const groupsByProject = computed(() => new Map(projectGroups().flatMap((group) =>
  group.members.map((member) => [projectKey(member), group] as const))));
export const projectGroup = (project: Pick<ProjectView, "envId" | "projectId">) => groupsByProject().get(projectKey(project));
export const workspacesIn = (envId: string) => projectsByEnv.of(envId).filter((project) => !isScratch(project));
export const scratchProjectIn = (envId: string) => projectsByEnv.of(envId).find((project) => isScratch(project));
export const scratchProject = () => scratchProjectIn(LOCAL);
export const scratchProjects = () => projectsSignal().filter((project) => isScratch(project));

export const threadKey = (thread: ThreadRef) => `${thread.envId}/${thread.threadId}`;
export const indexThreads = (list: ThreadView[]) => new Map(list.map((thread) => [threadKey(thread), thread]));
const threadsByKey = computed(() => indexThreads(threadsSignal()));
const firstThreadById = computed(() => firstBy(threadsSignal(), thread => thread.threadId));
const threadsByProject = computed(() => groupBy(threadsSignal(), projectKey));
export const allThreads = threadsSignal;
export const threads = computed(() => threadsSignal().filter((thread) => !thread.archived));
export const isDone = (thread: Pick<ThreadView, "archived" | "done">) => thread.archived || thread.done;

export function threadOf(threadId: string, envId?: string): ThreadView | undefined {
  if (envId === undefined) return firstThreadById().get(threadId);
  return threadsByKey().get(threadKey({ envId, threadId }));
}

export const threadByKey = (key: string) => threadsByKey().get(key);

export function movedCopy(thread: ThreadView): boolean {
  const move = thread.handoff;
  if (move?.phase !== "moved" || !move.threadId) return false;
  const destination = hostKey(move.environmentId);
  const host = environmentOf(destination);
  if (!host?.enabled) return false;
  return host.connection === "online" || !!threadOf(move.threadId, destination);
}

export function parentOf(thread: ThreadView): ThreadRef | undefined {
  if (thread.parentThreadId) return { envId: thread.envId, threadId: thread.parentThreadId };
  if (!thread.remoteParent) return undefined;
  const parent = { envId: hostKey(thread.remoteParent.environmentId), threadId: thread.remoteParent.threadId };
  const deleted = isOnline(parent.envId) && !threadsByKey().has(threadKey(parent));
  return environmentOf(parent.envId)?.enabled && !deleted ? parent : undefined;
}

export function isRelayed(thread: ThreadView | undefined): boolean {
  if (thread?.creationSource !== "provider" || !thread.parentThreadId) return false;
  return threadOf(thread.parentThreadId, thread.envId)?.relayedChildren.includes(thread.threadId) === true;
}

export function stopsAlone(thread: ThreadView | undefined): boolean {
  if (!thread) return false;
  return !isRelayed(thread) || agentOf(thread.agentId, thread.envId)?.capabilities.stopSubagent === true;
}

export function projectOf(thread: ThreadView | undefined): ProjectView | undefined {
  if (!thread) return undefined;
  return projectsByKey().get(projectKey(thread));
}

export function rootOf(thread: ThreadView | undefined): string | undefined {
  return thread?.worktreePath ?? projectOf(thread)?.workspaceRoot;
}

export const isDrivePath = (path: string) => /^[a-z]:[\\/]/i.test(path);

export const isHostPath = (path: string) => path.startsWith("/") || path.startsWith("~/") || isDrivePath(path);

export function absolutePath(thread: ThreadView | undefined, path: string): string {
  if (isHostPath(path)) return path;
  const root = rootOf(thread);
  return root ? `${root}/${path}` : path;
}

export const hasApproval = (thread: ThreadRef) =>
  approvalsSignal().some((approval) => approval.threadId === thread.threadId && approval.envId === thread.envId);

export function isScratchThread(thread: ThreadView | undefined): boolean {
  return isScratch(projectOf(thread));
}

export function gitWorktreeOf(thread: ThreadView | undefined): string | undefined {
  return isScratchThread(thread) ? undefined : thread?.worktreePath ?? undefined;
}

export function allThreadsOf(project: Pick<ProjectView, "envId" | "projectId">): ThreadView[] {
  return threadsByProject().get(projectKey(project)) ?? [];
}

type Families = {
  children: (parent: ThreadRef) => readonly ThreadView[];
  progress: (child: ThreadRef) => string | undefined;
};

const familiesBySnapshot = new WeakMap<ThreadView[], Families>();

export function threadFamilies(all: ThreadView[]): Families {
  const previous = familiesBySnapshot.get(all);
  if (previous) return previous;
  const children = new Map<string, ThreadView[]>();
  const progress = new Map<string, string>();
  for (const child of all) {
    const envId = child.envId;
    for (const work of child.background ?? []) {
      if (work.childThreadId && work.progress) progress.set(threadKey({ envId, threadId: work.childThreadId }), work.progress);
    }
    if (!child.parentThreadId) continue;
    const parent = threadKey({ envId, threadId: child.parentThreadId });
    const siblings = children.get(parent);
    if (siblings) siblings.push(child);
    else children.set(parent, [child]);
  }
  const result: Families = {
    children: parent => children.get(threadKey(parent)) ?? [],
    progress: child => progress.get(threadKey(child)),
  };
  familiesBySnapshot.set(all, result);
  return result;
}

export function descendantsOf(root: ThreadRef, all: ThreadView[]): ThreadView[] {
  const families = threadFamilies(all);
  const seen = new Set([root.threadId]);
  const descendants: ThreadView[] = [];
  function append(parent: ThreadRef) {
    for (const thread of families.children(parent)) {
      if (seen.has(thread.threadId)) continue;
      seen.add(thread.threadId);
      descendants.push(thread);
    }
  }
  append(root);
  for (const thread of descendants) append(thread);
  return descendants;
}

export function groupApprovals(byKey: ReadonlyMap<string, ThreadView>, pending: ApprovalView[]) {
  const grouped = new Map<string, ApprovalView[]>();
  for (const approval of pending) {
    let thread = byKey.get(threadKey(approval));
    if (!thread || thread.archived) continue;
    const seen = new Set<ThreadView>();
    while (thread && !seen.has(thread)) {
      seen.add(thread);
      if (!thread.archived) {
        const key = threadKey(thread);
        const family = grouped.get(key);
        if (family) family.push(approval);
        else grouped.set(key, [approval]);
      }
      thread = thread.parentThreadId ? byKey.get(threadKey({ envId: thread.envId, threadId: thread.parentThreadId })) : undefined;
    }
  }
  return grouped;
}

const approvalsByThread = computed(() => {
  const pending = approvalsSignal();
  return pending.length === 0 ? undefined : groupApprovals(threadsByKey(), pending);
});

export function approvalsFor(threadId: string | null, envId?: string | null): readonly ApprovalView[] {
  if (!threadId) return [];
  const grouped = approvalsByThread();
  if (!grouped) return [];
  const env = envId ?? threadOf(threadId)?.envId;
  return env === undefined ? [] : grouped.get(threadKey({ envId: env, threadId })) ?? [];
}

export function mergeThreadRows(previous: ThreadView[], changes: ThreadView[], replaced?: ThreadView[], removed: string[] = []): ThreadView[] {
  if (!changes.length && !removed.length) return previous;
  const replacing = new Set(removed);
  for (const row of changes) replacing.add(row.threadId);
  const next: ThreadView[] = [];
  let index = 0;
  for (const row of previous) {
    if (replacing.has(row.threadId)) {
      replaced?.push(row);
      continue;
    }
    while (index < changes.length) {
      const update = changes[index];
      if (!update || row.updatedAt > update.updatedAt || (row.updatedAt === update.updatedAt && row.threadId < update.threadId)) break;
      next.push(update);
      index++;
    }
    next.push(row);
  }
  for (const row of changes.slice(index)) next.push(row);
  return next;
}

function receiveThreads(envId: string, { reset, threads, removed }: ThreadListUpdate) {
  const rows = threadsByEnv.of(envId);
  const previous = reset ? rows : [];
  const next = reset ? threads : mergeThreadRows(rows, threads, previous, removed);
  threadsByEnv.set(envId, next);
  threadsArrived.emit();
  if (isLive() && previous.length) threadsChanged.emit(previous, threads);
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

export function perEnvironment<T>() {
  const store = signal<Record<string, T>>({});
  return {
    all: () => store(),
    put(envId: string, value: T | null | undefined) {
      const next = { ...store() };
      if (value) next[envId] = value;
      else delete next[envId];
      store.set(next);
    },
  };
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
  function stop() {
    for (const unsubscribe of stops) unsubscribe();
  }
  const current = () => subscriptions.get(envId) === stop;
  const stops = [
    Client.onProjects(envId, (next) => { if (current()) projectsByEnv.set(envId, next); }),
    Client.onThreads(envId, (next) => { if (current()) receiveThreads(envId, next); }),
    Client.onAgents(envId, (next) => { if (current()) agentsByEnv.set(envId, next); }),
    Client.onSettings(envId, (next) => { if (current()) receiveSettings(envId, next); }),
  ];
  subscriptions.set(envId, stop);
  receiveSettings(envId, Client.settings(envId));
  projectsByEnv.set(envId, Client.projects(envId));
  agentsByEnv.set(envId, Client.agents(envId));
  receiveThreads(envId, { reset: true, threads: Client.threads(envId), removed: [] });
  startHooks(envId);
}

function syncSubscriptions(wanted: ReadonlyMap<string, EnvironmentView>) {
  for (const id of wanted.keys()) if (id !== LOCAL && !subscriptions.has(id)) subscribe(id);
  for (const [envId, stop] of subscriptions) {
    if (wanted.has(envId)) continue;
    stop();
    subscriptions.delete(envId);
    stopHooks(envId);
    batch(() => {
      projectsByEnv.drop(envId);
      agentsByEnv.drop(envId);
      settingsByEnv.set(Object.fromEntries(Object.entries(settingsByEnv()).filter(([key]) => key !== envId)));
      threadsByEnv.drop(envId);
    });
  }
}

Client.onEnvironments((next) => {
  const before = environmentsById();
  environmentsSignal.set(next);
  const present = environmentsById();
  syncSubscriptions(present);
  for (const env of next) recovery.track(env.envId, env.connection);
  for (const envId of before.keys()) if (!present.has(envId)) recovery.track(envId, undefined);
  for (const env of next) if (env.connection !== before.get(env.envId)?.connection) connectionChanged.emit(env.envId, env.connection);
});
syncSubscriptions(environmentsById());
for (const env of environmentsSignal()) recovery.track(env.envId, env.connection);
Client.onProjects(LOCAL, (next) => projectsByEnv.set(LOCAL, next));
Client.onThreads(LOCAL, (next) => receiveThreads(LOCAL, next));
Client.onAgents(LOCAL, (next) => agentsByEnv.set(LOCAL, next));
Client.onSettings(LOCAL, (next) => receiveSettings(LOCAL, next));
Client.onApprovals((next) => {
  approvalsSignal.set(next);
  const current = new Set(next.map((approval) => approval.requestId));
  const added = next.filter((approval) => !seenApprovals.has(approval.requestId));
  const removed = [...seenApprovals].filter((id) => !current.has(id));
  seenApprovals.clear();
  for (const id of current) seenApprovals.add(id);
  if (isLive() && (added.length > 0 || removed.length > 0)) approvalsChanged.emit(added, removed);
});
