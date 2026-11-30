import { batch, signal, Storage, type Signal } from "nsh";
import {
  Client,
  type ActionResult,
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

const LOCAL = "local";
const SCENE = "approval";
const sceneKey = "scene";

type Selection = { envId: string; threadId: string };
type ItemEntry = { value: Signal<ItemView | undefined>; stop: () => void };

const environmentsSignal = signal<EnvironmentView[]>(Client.environments());
const projectsSignal = signal<ProjectView[]>(Client.projects(LOCAL));
const threadsSignal = signal<ThreadView[]>(Client.threads(LOCAL));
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
Client.onApprovals((next) => approvalsSignal.set(next));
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

function selectDefault() {
  if (selection()) return;
  const first = threadsSignal().find((thread) => !thread.parentThreadId);
  if (first) openThread(first.threadId, first.envId);
}

export const environments = () => environmentsSignal();
export const localEnvironment = () => environmentsSignal().find((env) => env.envId === LOCAL);
export const projects = () => projectsSignal();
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
  return Client.startScene(SCENE, mode);
}

export async function bootScene() {
  const saved = await Storage.getItem(sceneKey).catch(() => null);
  const mode: SceneMode = saved === "manual" || saved === "final" ? saved : "live";
  await startScene(mode);
}

export function resolveApproval(approval: ApprovalView, decision: Decision): Promise<ActionResult> {
  return Client.resolvePermission(approval.envId, approval.requestId, decision);
}

export function sendMessage(text: string): ActionResult {
  const selected = selection();
  if (!selected) return { ok: false, code: "unknown_thread" };
  return Client.sendMessage(selected.envId, selected.threadId, text);
}

export function cancelRun(): ActionResult {
  const selected = selection();
  if (!selected) return { ok: false, code: "unknown_thread" };
  return Client.cancelRun(selected.envId, selected.threadId);
}

export function updatePermission(mode: string): ActionResult {
  const selected = selection();
  if (!selected) return { ok: false, code: "unknown_thread" };
  return Client.updateThread(selected.envId, selected.threadId, mode);
}
