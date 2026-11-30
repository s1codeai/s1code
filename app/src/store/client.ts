import { batch, signal, Storage, type Signal } from "nsh";
import {
  Client,
  type ActionResult,
  type AgentView,
  type ApprovalView,
  type EnvironmentView,
  type ItemUpdate,
  type ItemView,
  type ProjectView,
  type SceneView,
  type ThreadView,
  type TurnView,
} from "s1-native";

export type {
  ActionResult,
  AgentView,
  ApprovalView,
  EnvironmentView,
  HunkView,
  ItemView,
  PlanEntryView,
  ProjectView,
  SceneView,
  ThreadView,
  TurnView,
} from "s1-native";

export type Decision = "deny" | "allow_once" | "allow_session";
export type SceneMode = "live" | "manual" | "final";
export type Source = "pending" | "scene" | "live";

const LOCAL = "local";
const SCENE = "approval";
const sceneKey = "scene";

type Selection = { envId: string; threadId: string };
type ItemEntry = { value: Signal<ItemView | undefined>; stop: () => void };

const environmentsSignal = signal<EnvironmentView[]>(Client.environments());
const projectsSignal = signal<ProjectView[]>(Client.projects(LOCAL));
const threadsSignal = signal<ThreadView[]>(Client.threads(LOCAL));
const agentsSignal = signal<AgentView[]>(Client.agents(LOCAL));
const sourceSignal = signal<Source>("pending");
const composingNew = signal(false);
const loadingOlder = signal(false);
const preferredProjectSignal = signal<string | null>(null);
const seenApprovals = new Set<string>();
const approvalListeners = new Set<(added: ApprovalView[], removed: string[]) => void>();
const approvalsSignal = signal<ApprovalView[]>(Client.approvals());
const sceneSignal = signal<SceneView>(Client.scene());
const selection = signal<Selection | null>(null);
const itemIdsSignal = signal<string[]>([]);
const turnsSignal = signal<TurnView[]>([]);
const items = new Map<string, ItemEntry>();
let threadStops: (() => void)[] = [];

Client.onEnvironments((next) => environmentsSignal.set(next));
Client.onProjects(LOCAL, (next) => projectsSignal.set(next));
Client.onThreads(LOCAL, (next) => {
  threadsSignal.set(next);
  selectDefault();
});
Client.onAgents(LOCAL, (next) => agentsSignal.set(next));
Client.onApprovals((next) => {
  approvalsSignal.set(next);
  const current = new Set(next.map((approval) => approval.requestId));
  const added = next.filter((approval) => !seenApprovals.has(approval.requestId));
  const removed = [...seenApprovals].filter((id) => !current.has(id));
  seenApprovals.clear();
  for (const id of current) seenApprovals.add(id);
  if (sourceSignal() !== "live" || (added.length === 0 && removed.length === 0)) return;
  for (const listener of approvalListeners) listener(added, removed);
});

export function onApprovalsChanged(listener: (added: ApprovalView[], removed: string[]) => void): () => void {
  approvalListeners.add(listener);
  return () => approvalListeners.delete(listener);
}
Client.onScene((next) => sceneSignal.set(next));

function applyUpdate(value: Signal<ItemView | undefined>, update: ItemUpdate) {
  if (update.kind === "append") {
    value.update((current) => (current ? { ...current, text: current.text + update.text } : current));
  } else if (update.item) {
    value.set(update.item);
  }
}

function syncItems(envId: string, ids: string[]) {
  const keep = new Set(ids);
  for (const [id, entry] of items) {
    if (!keep.has(id)) {
      entry.stop();
      items.delete(id);
    }
  }
  batch(() => {
    for (const id of ids) {
      if (items.has(id)) continue;
      const value = signal<ItemView | undefined>(Client.item(envId, id) ?? undefined);
      const stop = Client.onItem(envId, id, (update) => applyUpdate(value, update));
      items.set(id, { value, stop });
    }
    itemIdsSignal.set(ids);
  });
}

function releaseThread() {
  for (const stop of threadStops) stop();
  threadStops = [];
  for (const entry of items.values()) entry.stop();
  items.clear();
}

export function openThread(threadId: string, envId: string = LOCAL) {
  composingNew.set(false);
  const current = selection();
  if (current && current.envId === envId && current.threadId === threadId) return;
  releaseThread();
  selection.set({ envId, threadId });
  syncItems(envId, Client.threadItems(envId, threadId));
  turnsSignal.set(Client.turns(envId, threadId));
  threadStops = [
    Client.onThreadItems(envId, threadId, (ids) => syncItems(envId, ids)),
    Client.onTurns(envId, threadId, (next) => turnsSignal.set(next)),
  ];
}

export function startNewThread(projectId?: string) {
  if (projectId) preferredProjectSignal.set(projectId);
  releaseThread();
  selection.set(null);
  itemIdsSignal.set([]);
  turnsSignal.set([]);
  composingNew.set(true);
}

function selectDefault() {
  if (selection() || composingNew()) return;
  const first = threadsSignal().find((thread) => !thread.parentThreadId);
  if (first) openThread(first.threadId, first.envId);
}

export const environments = () => environmentsSignal();
export const localEnvironment = () => environmentsSignal().find((env) => env.envId === LOCAL);
export const projects = () => projectsSignal();
export const agents = () => agentsSignal();
export const preferredProject = () => preferredProjectSignal();
export const setPreferredProject = (projectId: string | null) => preferredProjectSignal.set(projectId);
export const source = () => sourceSignal();
export const threads = () => threadsSignal();
export const approvals = () => approvalsSignal();
export const scene = () => sceneSignal();
export const currentItemIds = () => itemIdsSignal();
export const currentTurns = () => turnsSignal();
export const currentThreadId = () => selection()?.threadId ?? null;

export const item = (id: string) => items.get(id)?.value();

export function currentThread(): ThreadView | undefined {
  const selected = selection();
  if (!selected) return undefined;
  return threadsSignal().find((thread) => thread.threadId === selected.threadId && thread.envId === selected.envId);
}

export function projectOf(thread: ThreadView | undefined): ProjectView | undefined {
  if (!thread) return undefined;
  return projectsSignal().find((project) => project.projectId === thread.projectId && project.envId === thread.envId);
}

export function threadsOf(project: ProjectView): ThreadView[] {
  return threadsSignal().filter((thread) => thread.projectId === project.projectId && thread.envId === project.envId);
}

export function approvalsFor(threadId: string | null): ApprovalView[] {
  if (!threadId) return [];
  const children = new Set(
    threadsSignal()
      .filter((thread) => thread.parentThreadId === threadId)
      .map((thread) => thread.threadId),
  );
  return approvalsSignal().filter((approval) => approval.threadId === threadId || children.has(approval.threadId));
}

export function threadStatus(thread: ThreadView): string {
  const selected = selection();
  const open = selected && selected.threadId === thread.threadId && selected.envId === thread.envId;
  if (!open || thread.status !== "running") return thread.status;
  const turns = turnsSignal();
  const settled = turns.length > 0 && turns.every((turn) => turn.endedAt != null);
  return settled ? "idle" : thread.status;
}

export function startScene(mode: SceneMode): Promise<ActionResult> {
  sourceSignal.set("scene");
  return Client.startScene(SCENE, mode);
}

function sceneMode(saved: string | null): SceneMode | null {
  return saved === "live" || saved === "manual" || saved === "final" ? saved : null;
}

export async function boot() {
  const saved = sceneMode(await Storage.getItem(sceneKey).catch(() => null));
  if (saved === null && Client.canConnect()) {
    sourceSignal.set("live");
    await Client.connectLocal();
    selectDefault();
    return;
  }
  await startScene(saved ?? "live");
}

function failed(code: string): ActionResult {
  return { ok: false, code };
}

export function resolveApproval(approval: ApprovalView, decision: Decision): Promise<ActionResult> {
  return Client.resolvePermission(approval.envId, approval.requestId, decision);
}

export async function sendMessage(text: string): Promise<ActionResult> {
  const selected = selection();
  if (!selected) return failed("unknown_thread");
  return Client.sendMessage(selected.envId, selected.threadId, text);
}

export async function cancelRun(): Promise<ActionResult> {
  const selected = selection();
  if (!selected) return failed("unknown_thread");
  return Client.cancelRun(selected.envId, selected.threadId);
}

export async function updatePermission(mode: string): Promise<ActionResult> {
  const selected = selection();
  if (!selected) return failed("unknown_thread");
  return Client.updateThread(selected.envId, selected.threadId, mode);
}

export async function freshContext(): Promise<ActionResult> {
  const selected = selection();
  if (!selected) return failed("unknown_thread");
  return Client.freshContext(selected.envId, selected.threadId);
}

export async function archiveThread(thread?: ThreadView): Promise<ActionResult> {
  const selected = selection();
  const target = thread ? { envId: thread.envId, threadId: thread.threadId } : selected;
  if (!target) return failed("unknown_thread");
  const result = await Client.archiveThread(target.envId, target.threadId);
  if (result.ok && selected && selected.threadId === target.threadId && selected.envId === target.envId) startNewThread();
  return result;
}

export async function addProject(title: string): Promise<ActionResult | null> {
  const path = await Client.pickFolder(title);
  if (!path) return null;
  const result = await Client.createProject(LOCAL, path);
  if (result.ok && result.id) preferredProjectSignal.set(result.id);
  return result;
}

function titleFrom(text: string): string {
  const line = text.trim().split("\n")[0] ?? "";
  return line.length > 60 ? `${line.slice(0, 57)}...` : line;
}

export async function startThread(projectId: string, agentId: string, mode: string, text: string): Promise<ActionResult> {
  if (!text.trim()) return failed("empty_message");
  const created = await Client.createThread(LOCAL, projectId, agentId, mode, titleFrom(text));
  if (!created.ok || !created.id) return created;
  preferredProjectSignal.set(projectId);
  openThread(created.id, LOCAL);
  return Client.sendMessage(LOCAL, created.id, text);
}

export async function loadOlder() {
  const selected = selection();
  if (!selected || loadingOlder()) return;
  if (!Client.hasOlder(selected.envId, selected.threadId)) return;
  loadingOlder.set(true);
  try {
    await Client.loadOlder(selected.envId, selected.threadId);
  } finally {
    loadingOlder.set(false);
  }
}
