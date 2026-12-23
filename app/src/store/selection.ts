import { batch, signal } from "nsh";
import { Client } from "s1-native";
import { mainFeed, sideFeed } from "./feed";
import { launchHolding, launchOf } from "./launches";
import { newDrafts } from "./newDrafts";
import { threadModel } from "./models";
import { agentsIn, allThreads, connect, defaultEnvId, environmentOf, isDone, hostKey, LOCAL, movedCopy, NO_WORKSPACE, onThreadsArrived, scratchProjectIn, settingsIn, workspacesIn } from "./session";
import type { ModelSelectionView, PermissionMode, ProjectGroupView, ProjectView, PullRequestCheckoutView, ReviewScope, ThreadView, WorkspaceRequest } from "./types";

export const forgePage = signal<ReviewScope | null>(null);

const composingNew = signal(false);
const viewedLaunch = signal<string | null>(null);
export const selectedLaunch = () => (currentThreadId() || forgePage() ? undefined : launchOf(viewedLaunch()));
export function showLaunch(id: string | null) {
  batch(() => {
    mainFeed.close();
    composingNew.set(true);
    forgePage.set(null);
    viewedLaunch.set(id);
  });
}
const issueSeed = signal<{ projectId: string; url: string } | null>(null);
export const draftIssue = () => issueSeed();
export const clearDraftIssue = () => issueSeed.set(null);
export type ProjectTarget = { envId: string; projectId: string | null };
const newThreadTarget = signal<ProjectTarget>({ envId: LOCAL, projectId: null });
const workspaceSeed = signal<{ projectId: string; request: WorkspaceRequest } | null>(null);
const draftAgent = signal<string | null>(null);
const draftRevision = signal(0);
const session = signal<string | null>(null);
export const draftSession = () => session();
const carriedModel = signal<ModelSelectionView | undefined>(undefined);

export const currentThread = mainFeed.thread;
export const currentThreadId = mainFeed.threadId;
export const currentEnvId = mainFeed.envId;
export const currentItemIds = mainFeed.itemIds;
export const currentTurns = mainFeed.turns;
export const item = mainFeed.item;

export const isComposingNew = () => composingNew();
export function newThreadEnv(): string {
  const envId = newThreadTarget().envId;
  return environmentOf(envId) ? envId : defaultEnvId();
}
export const preferredProject = () => (newThreadTarget().envId === newThreadEnv() ? newThreadTarget().projectId : null);
export const setPreferredProject = (projectId: string | null) => newThreadTarget.set({ envId: newThreadEnv(), projectId });
export function setNewThreadTarget(target: ProjectTarget) {
  batch(() => {
    if (target.envId !== newThreadTarget().envId) {
      workspaceSeed.set(null);
      draftAgent.set(null);
      carriedModel.set(undefined);
    }
    newThreadTarget.set(target);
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

export function newThreadKey(): string {
  const seed = workspaceSeed();
  const checkout = seed && seed.projectId === newThreadProject()?.projectId ? seed.request.pullRequestCheckout?.pullRequest.url : undefined;
  return Client.newThreadDraftKey(newThreadEnv(), checkout ?? session() ?? undefined);
}

export const composedKey = () => (currentThreadId() === null && !forgePage() && !selectedLaunch() ? newThreadKey() : null);

const unusedSession = () => (newDrafts().some(({ choice }) => choice.session === session()) ? Date.now().toString(36) : session());

export const clearDraftWorkspaceSeed = () => workspaceSeed.set(null);
export const draftAgentId = () => draftAgent();
export const newDraftRevision = () => draftRevision();
export const clearDraftAgent = () => draftAgent.set(null);

export function newThreadSelection(projectId: string | undefined, envId: string): ModelSelectionView | undefined {
  agentsIn(envId);
  settingsIn(envId);
  return Client.newThreadSelectionIn(envId, projectId, draftAgent() ?? undefined, carriedModel()) ?? undefined;
}

export function newThreadPermission(envId: string, projectId?: string): PermissionMode {
  settingsIn(envId);
  return Client.newThreadPermission(envId, projectId);
}

export function openThread(threadId: string, environment: string) {
  const envId = hostKey(environment);
  const launch = launchHolding(threadId, envId);
  if (launch) return showLaunch(launch.id);
  batch(() => {
    forgePage.set(null);
    composingNew.set(false);
    viewedLaunch.set(null);
    if (mainFeed.watch(envId, threadId)) void Client.refreshGitStatus(envId, threadId);
  });
}

export function startNewThread(target?: ProjectTarget, options: { providerId?: string; session?: string | null } = {}) {
  batch(() => {
    session.set(options.session === undefined ? unusedSession() : options.session);
    forgePage.set(null);
    const thread = currentThread();
    if (target) newThreadTarget.set(target);
    carriedModel.set(thread && thread.envId === newThreadEnv() ? threadModel(thread) : undefined);
    draftAgent.set(options.providerId ?? null);
    draftRevision.update((revision) => revision + 1);
    workspaceSeed.set(null);
    clearDraftIssue();
    showLaunch(null);
  });
}

export function seedNewThread(target: ProjectTarget, draft: string | null, workspace: WorkspaceRequest, issueUrl: string | undefined) {
  const { projectId } = target;
  batch(() => {
    session.set(draft);
    setNewThreadTarget(target);
    workspaceSeed.set(projectId && workspace.pullRequestCheckout ? { projectId, request: workspace } : null);
    issueSeed.set(projectId && issueUrl ? { projectId, url: issueUrl } : null);
  });
}

export function preferredGroupProject(group: ProjectGroupView) {
  const viewed = currentThread();
  const target = viewed ?? newThreadTarget();
  return group.members.find((project) => project.projectId === target.projectId && project.envId === target.envId)
    ?? group.targets.find((project) => project.envId === target.envId)
    ?? group.representative;
}

export function startNewThreadHere() {
  const thread = currentThread();
  startNewThread(thread ? { envId: thread.envId, projectId: thread.projectId } : undefined);
}

export function startNewThreadOnBranch(thread: ThreadView) {
  batch(() => {
    startNewThread({ envId: thread.envId, projectId: thread.projectId });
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

export function startNewThreadFromPullRequest(project: ProjectView, checkout: PullRequestCheckoutView) {
  const projectId = project.projectId;
  batch(() => {
    startNewThread({ envId: project.envId, projectId });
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

export function startNewThreadFromIssue(project: ProjectView, url: string) {
  batch(() => {
    startNewThread({ envId: project.envId, projectId: project.projectId });
    issueSeed.set({ projectId: project.projectId, url });
  });
}

function selectDefault() {
  if (mainFeed.selection() || composingNew() || forgePage()) return;
  const first = allThreads().find((thread) => !thread.parentThreadId && !isDone(thread) && !movedCopy(thread));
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

export function watchSubagent(threadId: string, envId: string) {
  sideFeed.watch(envId, threadId);
}

export const unwatchSubagent = sideFeed.close;

onThreadsArrived(selectDefault);
