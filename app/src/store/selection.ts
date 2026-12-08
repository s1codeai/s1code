import { batch, signal } from "nsh";
import { Client } from "s1-native";
import { mainFeed, sideFeed } from "./feed";
import { threadModel } from "./models";
import { agentsIn, allThreads, connect, environmentOf, LOCAL, NO_WORKSPACE, onThreadsArrived, scratchProjectIn, settings, workspacesIn } from "./session";
import type { ForgeListKind, ModelSelectionView, PullRequestCheckoutView, ThreadView, WorkspaceRequest } from "./types";

export const forgePage = signal<ForgeListKind | null>(null);

const composingNew = signal(false);
const issueSeed = signal<{ projectId: string; url: string } | null>(null);
export const draftIssue = () => issueSeed();
export const clearDraftIssue = () => issueSeed.set(null);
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
export function newThreadEnv(): string {
  const envId = newThreadEnvSignal();
  return environmentOf(envId) ? envId : LOCAL;
}
export function setNewThreadEnv(envId: string) {
  if (envId === newThreadEnvSignal()) return;
  batch(() => {
    newThreadEnvSignal.set(envId);
    preferredProjectSignal.set(null);
    workspaceSeed.set(null);
  });
}

export function newThreadUsesScratch(): boolean {
  const envId = newThreadEnv();
  const preferred = preferredProject();
  return preferred === NO_WORKSPACE || (preferred !== null && preferred === scratchProjectIn(envId)?.projectId) || workspacesIn(envId).length === 0;
}

export function newThreadProject() {
  const envId = newThreadEnv();
  if (newThreadUsesScratch()) return scratchProjectIn(envId);
  const list = workspacesIn(envId);
  return list.find((project) => project.projectId === preferredProject()) ?? list[0];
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
  batch(() => {
    forgePage.set(null);
    composingNew.set(false);
    if (mainFeed.watch(envId, threadId)) void Client.refreshGitStatus(envId, threadId);
  });
}

export function startNewThread(projectId?: string, providerId?: string, envId?: string) {
  batch(() => {
    forgePage.set(null);
    const thread = currentThread();
    carriedModel.set(thread ? threadModel(thread) : undefined);
    draftAgent.set(providerId ?? null);
    draftRevision.update((revision) => revision + 1);
    workspaceSeed.set(null);
    clearDraftIssue();
    if (envId) newThreadEnvSignal.set(envId);
    if (projectId) preferredProjectSignal.set(projectId);
    mainFeed.close();
    composingNew.set(true);
  });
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

export function startNewThreadFromPullRequest(projectId: string, checkout: PullRequestCheckoutView) {
  batch(() => {
    startNewThread(projectId);
    workspaceSeed.set({
      projectId,
      request: {
        mode: checkout.worktreePath ? "existingWorktree" : "root",
        path: checkout.worktreePath,
        branch: checkout.branch,
        pullRequestCheckout: checkout,
      },
    });
  });
}

export function startNewThreadFromIssue(projectId: string, url: string) {
  batch(() => {
    startNewThread(projectId);
    issueSeed.set({ projectId, url });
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
