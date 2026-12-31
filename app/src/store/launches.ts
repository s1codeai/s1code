import { computed, signal, type Signal } from "nsh";
import { allThreads, isScratchThread, threadKey } from "./session";
import type { AttachmentView, DraftMessageView, ModelSelectionView, PermissionMode, ThreadRef, ThreadView, WorkspaceRequest } from "./types";

export type LaunchChoice = {
  envId: string;
  key: string;
  session: string | null;
  projectId: string | null;
  agentId: string;
  selection: ModelSelectionView;
  permission: PermissionMode;
  plan: boolean;
  workspace: WorkspaceRequest;
  issueUrl?: string;
};

export type LaunchProblem = {
  text: string;
  detail?: string | null;
  localFallback?: boolean;
  uncertain?: boolean;
  interrupted?: boolean;
};

export type LaunchMessage = DraftMessageView & { files: AttachmentView[] };

export type SideLaunch = {
  parent: ThreadView;
  changed: boolean;
  present: () => boolean;
  landed: (thread: ThreadRef) => void;
};

export type Launch = LaunchMessage & {
  id: string;
  draftKey: Signal<string | null>;
  choice: LaunchChoice;
  target: string;
  title: string;
  text: string;
  queued: LaunchMessage[];
  startedAt: number;
  known: ReadonlySet<string>;
  commandId?: string;
  projectId?: string;
  threadId?: string;
  waiting?: boolean;
  problem?: LaunchProblem;
  claimed?: (thread: ThreadRef) => void;
  side?: SideLaunch;
};

const list = signal<Launch[]>([]);
const origins = new Map<string, string>();

export const launches = () => list();
export const launchOf = (id: string | null) => list().find((launch) => launch.id === id);
export const addLaunch = (launch: Launch) => list.update((current) => [...current, launch]);
export function removeLaunch(id: string, destination: string | null = null) {
  launchOf(id)?.draftKey.set(destination);
  list.update((current) => current.filter((launch) => launch.id !== id));
}
export const updateLaunch = (id: string, patch: Partial<Launch>) =>
  list.update((current) => current.map((launch) => (launch.id === id ? { ...launch, ...patch } : launch)));

export const launchHolding = (threadId: string, envId: string) =>
  list().find(({ choice, problem, ...launch }) => !launch.side && launch.threadId === threadId && choice.envId === envId && (!problem || choice.issueUrl));

export const launchOrigin = (thread: ThreadRef) => origins.get(threadKey(thread));

export function claimThread(id: string, projectId: string, threadId: string) {
  const launch = launchOf(id);
  if (launch) origins.set(threadKey({ envId: launch.choice.envId, threadId }), id);
  updateLaunch(id, { projectId, threadId });
  if (launch) launch.claimed?.({ envId: launch.choice.envId, threadId });
}

export const unlistedLaunches = computed(() =>
  list().filter(({ problem, threadId, choice, side }) => !side && (
    problem || !threadId || !allThreads().some((thread) => thread.envId === choice.envId && thread.threadId === threadId))).reverse());

const unanswered = computed(() => list().filter(({ threadId, waiting, problem, side }) => !side && !threadId && !waiting && !problem));

export function isUnclaimed(thread: ThreadView): boolean {
  return unanswered().some(({ choice: { envId, projectId }, known }) =>
    thread.envId === envId && (projectId === null ? isScratchThread(thread) : thread.projectId === projectId)
    && !known.has(threadKey(thread)) && !launchOrigin(thread));
}
