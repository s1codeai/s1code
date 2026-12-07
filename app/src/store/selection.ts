import { batch, signal } from "nsh";
import { Client } from "s1-native";
import { mainFeed, sideFeed } from "./feed";
import { threadModel } from "./models";
import { agentsIn, allThreads, connect, LOCAL, onThreadsArrived, settings } from "./session";
import type { ModelSelectionView, ThreadView, WorkspaceRequest } from "./types";

const composingNew = signal(false);
const preferredProjectSignal = signal<string | null>(null);
const newThreadEnvSignal = signal<string>(LOCAL);
const workspaceSeed = signal<{ projectId: string; request: WorkspaceRequest } | null>(null);
const draftAgent = signal<string | null>(null);
const draftRevision = signal(0);
const carriedModel = signal<ModelSelectionView | undefined>(undefined);

export const currentThread = mainFeed.thread;
export const currentThreadId = mainFeed.threadId;
export const currentEnvId = mainFeed.envId;
export const currentItemIds = mainFeed.itemIds;
export const currentTurns = mainFeed.turns;
export const item = mainFeed.item;

export const isComposingNew = () => composingNew();
export const preferredProject = () => preferredProjectSignal();
export const setPreferredProject = (projectId: string | null) => preferredProjectSignal.set(projectId);
export const newThreadEnv = () => newThreadEnvSignal();
export function setNewThreadEnv(envId: string) {
  if (envId === newThreadEnvSignal()) return;
  batch(() => {
    newThreadEnvSignal.set(envId);
    preferredProjectSignal.set(null);
    workspaceSeed.set(null);
  });
}
export const draftWorkspaceSeed = () => workspaceSeed();
export const clearDraftWorkspaceSeed = () => workspaceSeed.set(null);
export const draftAgentId = () => draftAgent();
export const newDraftRevision = () => draftRevision();
export const clearDraftAgent = () => draftAgent.set(null);

export function newThreadSelection(projectAgent?: string, envId: string = LOCAL): ModelSelectionView | undefined {
  agentsIn(envId);
  settings();
  return Client.newThreadSelectionIn(envId, projectAgent, draftAgent() ?? undefined, carriedModel()) ?? undefined;
}

export function openThread(threadId: string, envId: string = LOCAL) {
  composingNew.set(false);
  if (mainFeed.watch(envId, threadId)) void Client.refreshGitStatus(envId, threadId);
}

export function startNewThread(projectId?: string, providerId?: string, envId?: string) {
  const thread = currentThread();
  carriedModel.set(thread ? threadModel(thread) : undefined);
  draftAgent.set(providerId ?? null);
  draftRevision.update((revision) => revision + 1);
  workspaceSeed.set(null);
  if (envId) newThreadEnvSignal.set(envId);
  if (projectId) preferredProjectSignal.set(projectId);
  mainFeed.close();
  composingNew.set(true);
}

export function startNewThreadOnBranch(thread: ThreadView) {
  batch(() => {
    startNewThread(thread.projectId, undefined, thread.envId);
    workspaceSeed.set({
      projectId: thread.projectId,
      request: {
        mode: thread.worktreePath ? "existingWorktree" : "root",
        path: thread.worktreePath,
        branch: thread.gitStatus?.branch ?? thread.branch,
        startFromOrigin: false,
      },
    });
  });
}

function selectDefault() {
  if (mainFeed.selection() || composingNew()) return;
  const first = allThreads().find((thread) => !thread.parentThreadId && !thread.archived);
  if (first) openThread(first.threadId, first.envId);
}

export async function boot() {
  await connect();
  selectDefault();
}

export function refreshCurrentGitStatus() {
  const thread = currentThread();
  if (thread) void Client.refreshGitStatus(thread.envId, thread.threadId);
}

export function watchSubagent(threadId: string, envId: string = LOCAL) {
  sideFeed.watch(envId, threadId);
}

export const unwatchSubagent = sideFeed.close;

onThreadsArrived(selectDefault);
