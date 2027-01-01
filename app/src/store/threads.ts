import { Client, type AttachOutcome, type AttachmentPosition } from "s1-native";
import { Picker } from "nsh";
import { currentEnvId, currentThreadId, newThreadEnv, preferredProject, setPreferredProject, startNewThread } from "./selection";
import { modelFamilyName, modelOf } from "./models";
import { agentOf, NO_WORKSPACE, scratchProjectIn, settingsIn } from "./session";
import type { ActionResult, AnswerView, ApprovalView, Decision, DeliveryFailure, MergePlanView, MessageOptions, ModelSelectionView, PermissionMode, ProjectView, PullRequestCheckoutMode, PullRequestMergeMethod, PullRequestPanelTab, PullRequestUpdateMethod, PullRequestView, QueueAction, SecretValueView, StackPinView, ThreadIssueView, ThreadRef, ThreadView, TrackedFolderView, WorkspaceRequest } from "./types";

export type AttachTarget = { envId: string; key: string; allowFiles: boolean };
export type ChosenFile = { file: File | null; name: string; type: string; size: number };
export type Chosen = { uris: string[]; files: ChosenFile[] };

export const MAX_MEMORY_BYTES = 256 * 1024 * 1024;

export const composerDrafts = {
  key: (envId: string, threadId: string) => Client.draftKey(envId, threadId),
  restore: (json: string) => Client.draftsRestore(json),
  followMoves: () => Client.moveDrafts(),
  snapshot: () => Client.draftsSnapshot(),
  text: (threadId: string) => Client.draftText(threadId),
  message: (key: string) => Client.draftMessage(key),
  editMessage: (key: string, target: ThreadRef, itemId: string) => Client.draftEditMessage(key, target.envId, target.threadId, itemId),
  setText: (threadId: string, text: string) => Client.draftSetText(threadId, text),
  addContext: (threadId: string, record: object) => Client.draftAddContext(threadId, JSON.stringify(record)),
  contexts: (key: string) => Client.draftContexts(key),
  removeContext: (key: string, id: string) => Client.draftRemoveContext(key, id),
  supportsResult: (envId: string) => Client.supportsResultContext(envId),
  referenceOffsets: (threadId: string, text: string) => Client.draftReferenceOffsets(threadId, text),
  onChanged: (listener: () => void) => Client.onDraftsChanged(listener),
  launch: (envId: string, key: string, launch: string) => Client.draftLaunch(envId, key, launch),
  handOver: (from: string, to: string, text: string) => Client.draftHandOver(from, to, text),
  setAside: (key: string, id: string) => Client.draftSetAside(key, id),
  queueLaunch: (envId: string, launch: string) => Client.draftQueue(envId, launch),
  started: (thread: ThreadRef, launch: string) => Client.draftStarted(thread.envId, thread.threadId, launch),
  returnLaunch: (launch: string) => Client.draftReturn(launch),
  rejoinLaunch: (launch: string) => Client.draftRejoin(launch),
  finishLaunch: (launch: string) => Client.draftFinish(launch),
  attachments: (key: string) => Client.draftAttachments(key),
  editAttachments: (key: string, positions: AttachmentPosition[], removed: string[]) => Client.draftEditAttachments(key, positions, removed),
  attachData: ({ envId, key, allowFiles }: AttachTarget, files: { name: string; mime: string; data: Uint8Array }[]) =>
    Client.draftAttach(envId, key, files.map((file) => ({ ...file, size: file.data.length })), allowFiles),
  attachPaths: ({ envId, key, allowFiles }: AttachTarget, uris: string[]) => Client.draftAttachFiles(envId, key, uris, allowFiles),
  attachFiles: ({ envId, key, allowFiles }: AttachTarget, files: ChosenFile[]): AttachOutcome => {
    const outcome = Client.draftAttach(envId, key, files.map(({ name, type, size }) => ({ name, mime: type, size })), allowFiles);
    files.forEach(({ file }, index) => {
      const id = outcome.ids[index];
      if (id) void supplyFile(id, file);
    });
    return outcome;
  },
  attachChosen: (target: AttachTarget, { uris, files }: Chosen): AttachOutcome[] => [
    ...(uris.length ? [composerDrafts.attachPaths(target, uris)] : []),
    ...(files.length ? [composerDrafts.attachFiles(target, files)] : []),
  ],
  pickImages: async (): Promise<Chosen> => ({
    uris: [],
    files: (await Picker.pickImages({ multiple: true })).map(({ file }) => ({ file, name: file.name, type: file.type, size: file.size })),
  }),
  pickFiles: async (): Promise<Chosen> => {
    const uris = await Client.pickFileUris();
    return uris ? { uris, files: [] } : { uris: [], files: await Picker.pickFiles({ multiple: true, maxSize: MAX_MEMORY_BYTES }) };
  },
};

async function supplyFile(id: string, file: File | null) {
  const data = await file?.arrayBuffer().catch(() => undefined);
  Client.draftSupply(id, data && new Uint8Array(data));
}

export const plainContextText = (text: string) => text.includes("s1-context:") ? Client.plainContextText(text) : text;
export const revealPath = (path: string) => Client.revealPath(path);

export const renameProject = (project: ProjectView, name: string) => Client.renameProject(project.envId, project.projectId, name);
export const setProjectAgent = (project: ProjectView, agentId: string) => Client.setProjectAgent(project.envId, project.projectId, agentId);
export const setProjectSparsePatterns = (project: ProjectView, path: string | null) =>
  Client.setProjectSparsePatterns(project.envId, project.projectId, path);
export const setProjectTrackedFolders = (project: ProjectView, folders: TrackedFolderView[]) =>
  Client.setProjectTrackedFolders(project.envId, project.projectId, folders);
export const removeProject = (project: ProjectView) => Client.removeProject(project.envId, project.projectId);
export const projectWorktreeOptions = (project: Pick<ProjectView, "envId" | "projectId">) => Client.projectWorktreeOptions(project.envId, project.projectId);
export function startsInCheckout({ envId, projectId }: ProjectView) {
  settingsIn(envId);
  return Client.startsInCheckout(envId, projectId);
}

export const knownWorktreeOptions = (project: ProjectView) => Client.knownWorktreeOptions(project.envId, project.projectId) ?? undefined;

export const putBack = (thread: ThreadView) => Client.setDone(thread.envId, thread.threadId, false);
export const setPinned = (thread: ThreadView, pinned: boolean, pinnedAt?: number | null) =>
  Client.setPinned(thread.envId, thread.threadId, pinned, pinnedAt ?? undefined);
export const renameThread = (thread: ThreadView, title: string) => Client.renameThread(thread.envId, thread.threadId, title);
export const linkPullRequest = (thread: ThreadRef, url: string) => Client.linkPullRequest(thread.envId, thread.threadId, url);
export const linkIssue = (thread: ThreadRef, url: string) => Client.linkIssue(thread.envId, thread.threadId, url);
export const unlinkIssue = (thread: ThreadRef, issue: ThreadIssueView) =>
  Client.unlinkIssue(thread.envId, thread.threadId, issue.key);
export const loadIssue = (thread: ThreadRef, issue: ThreadIssueView, cacheKey?: string) =>
  Client.issueDetail(thread.envId, thread.threadId, issue.key, cacheKey);
export const loadIssueComments = (thread: ThreadRef, issue: ThreadIssueView, cursor: string) =>
  Client.issueComments(thread.envId, thread.threadId, issue.key, cursor);
export const setIssueState = (thread: ThreadRef, issue: ThreadIssueView, state: string) =>
  Client.setIssueState(thread.envId, thread.threadId, issue.key, state);
export const unlinkPullRequest = (thread: ThreadRef, pr: PullRequestView) =>
  Client.unlinkPullRequest(thread.envId, thread.threadId, pr.host, pr.repository, pr.number);
export const pullRequestReference = (reference: string) => Client.pullRequestReference(reference);
export const resolvePullRequest = (project: ProjectView, reference: string) =>
  Client.resolvePullRequest(project.envId, project.workspaceRoot, reference);
export const preparePullRequestThread = (project: ProjectView, reference: string, mode: PullRequestCheckoutMode) =>
  Client.preparePullRequestThread(project.envId, project.workspaceRoot, reference, mode);
const pullRequestKey = (pr: PullRequestView) => ({ host: pr.host, repository: pr.repository, number: pr.number });
export const watchPullRequest = (thread: ThreadRef, pr: PullRequestView, watching: boolean) =>
  Client.watchPullRequest(thread.envId, thread.threadId, pullRequestKey(pr), watching);
export const loadPullRequestPanel = (thread: ThreadRef, pr: PullRequestView, tab: PullRequestPanelTab, cursor: string | null, cacheKey?: string) =>
  Client.pullRequestPanel(thread.envId, thread.threadId, pullRequestKey(pr), tab, cursor ?? undefined, cacheKey);
export const loadPullRequestStack = (thread: ThreadRef, pr: PullRequestView) =>
  Client.pullRequestStack(thread.envId, thread.threadId, pullRequestKey(pr));
export const rebasePullRequestStack = (thread: ThreadRef, pr: PullRequestView, pin: StackPinView) =>
  Client.rebasePullRequestStack(thread.envId, thread.threadId, pullRequestKey(pr), pin);
export function preferredMergeMethod(thread: Pick<ThreadView, "envId" | "projectId">, allowed: PullRequestMergeMethod[], current: PullRequestMergeMethod | null, lastSelected: PullRequestMergeMethod) {
  settingsIn(thread.envId);
  return Client.preferredPullRequestMergeMethod(thread.envId, thread.projectId, allowed, current, lastSelected);
}

export const mergePullRequest = (thread: ThreadRef, pr: PullRequestView, plan: MergePlanView, version: string, pin?: StackPinView) =>
  Client.mergePullRequest(thread.envId, thread.threadId, pullRequestKey(pr), plan, version, pin);
export const mergePullRequestWhenReady = (thread: ThreadRef, pr: PullRequestView, plan: MergePlanView) =>
  Client.mergePullRequestWhenReady(thread.envId, thread.threadId, pullRequestKey(pr), plan);
export const cancelPullRequestMergeWait = (thread: ThreadRef, pr: PullRequestView) =>
  Client.cancelPullRequestMergeWait(thread.envId, thread.threadId, pullRequestKey(pr));
export const updatePullRequestBranch = (thread: ThreadRef, pr: PullRequestView, method: PullRequestUpdateMethod, head: string) =>
  Client.updatePullRequestBranch(thread.envId, thread.threadId, pullRequestKey(pr), method, head);
export const rerunPullRequestChecks = (thread: ThreadRef, pr: PullRequestView) =>
  Client.rerunPullRequestChecks(thread.envId, thread.threadId, pullRequestKey(pr));
export const markPullRequestReady = (thread: ThreadRef, pr: PullRequestView, version: string) =>
  Client.markPullRequestReady(thread.envId, thread.threadId, pullRequestKey(pr), version);
export const setThreadPlan = (thread: ThreadView, plan: boolean) =>
  Client.setInteractionMode(thread.envId, thread.threadId, plan ? "plan" : "default");

export const loadTurn = ({ envId, threadId }: ThreadRef, turnId: string) => Client.loadTurn(envId, threadId, turnId);
export const updateThreadModel = ({ envId, threadId }: ThreadRef, selection: ModelSelectionView) => Client.updateThreadModel(envId, threadId, selection);
export const updatePermission = (envId: string, threadId: string, mode: PermissionMode) => Client.updateThread(envId, threadId, mode);
export const cancelRun = (envId: string, threadId: string) => Client.cancelRun(envId, threadId);
export const answerQuestion = (envId: string, threadId: string, requestId: string, answers: AnswerView[]) =>
  Client.answerQuestion(envId, threadId, requestId, answers);
export const dismissQuestion = (envId: string, threadId: string, requestId: string) => Client.dismissQuestion(envId, threadId, requestId);
export const secretReady = (envId: string, threadId: string, itemId: string, values: SecretValueView[]) => Client.secretReady(envId, threadId, itemId, values);
export const answerSecret = (envId: string, threadId: string, itemId: string, values: SecretValueView[]) =>
  Client.answerSecret(envId, threadId, itemId, values);
export const declineSecret = (envId: string, threadId: string, itemId: string) => Client.declineSecret(envId, threadId, itemId);
export const resolveApproval = (approval: ApprovalView, decision: Decision) =>
  Client.resolvePermission(approval.envId, approval.requestId, decision);

export const recentOutput = (key: string) => Client.recentOutput(key);
export const commandOutput = (envId: string, threadId: string, itemId: string, key?: string) => Client.commandOutput(envId, threadId, itemId, key);
export const recentHtml = (key: string) => Client.recentHtml(key);
export const htmlRenderRead = (envId: string, threadId: string, attachmentId: string, key: string) =>
  Client.htmlRenderRead(envId, threadId, attachmentId, key);
export const recentFile = (key: string) => Client.recentFile(key);
export const workspaceFileRead = (thread: ThreadRef, path: string, key?: string) => Client.workspaceFileRead(thread.envId, thread.threadId, path, key);

type SendOptions = Partial<Omit<MessageOptions, "titleSeed">>;

const messageOptions = (envId: string, text: string, { freshContext = false, followUp, selection, draftKey }: SendOptions): MessageOptions =>
  ({ freshContext, followUp, selection, draftKey, titleSeed: titleFrom(text, envId) });

export const stageMessage = ({ envId, threadId }: ThreadRef, text: string, options: SendOptions = {}) =>
  Client.stageMessage(envId, threadId, text, messageOptions(envId, text, options));

export const stageText = ({ envId, threadId }: ThreadRef, text: string) =>
  Client.stageText(envId, threadId, text, messageOptions(envId, text, {}));

export const isDelivering = (thread: ThreadRef) => Client.delivering(thread.envId, thread.threadId);
export const updateQueued = (thread: ThreadRef, itemId: string, action: QueueAction, text?: string) =>
  Client.updateQueued(thread.envId, thread.threadId, itemId, action, text);
export const recallQueued = (thread: ThreadRef, itemId: string) => Client.recallQueued(thread.envId, thread.threadId, itemId);
export const canRestoreQueued = (envId: string) => Client.supportsQueueRestore(envId);
export const retryMessage = (thread: ThreadRef, itemId: string) => Client.retryMessage(thread.envId, thread.threadId, itemId);
export const withdrawMessage = (thread: ThreadRef, itemId: string) => Client.withdrawMessage(thread.envId, thread.threadId, itemId);
export const onDeliveryFailure = (listener: (failure: DeliveryFailure) => void) => Client.onDeliveryFailure(listener);

export async function implementPlan(thread: ThreadView, text: string): Promise<ActionResult> {
  return thread.interactionMode === "plan"
    ? Client.setInteractionMode(thread.envId, thread.threadId, "default", text)
    : stageText(thread, text);
}

export const markDone = (thread: ThreadView) => Client.setDone(thread.envId, thread.threadId, true);

export const discardUnusedSide = (thread: ThreadRef) => Client.discardUnusedSide(thread.envId, thread.threadId);

export async function deleteThread(thread: ThreadView): Promise<ActionResult> {
  const result = await Client.deleteThread(thread.envId, thread.threadId);
  if (result.ok && currentThreadId() === thread.threadId && currentEnvId() === thread.envId) startNewThread();
  return result;
}

export function addProjectAt(path: string, envId: string, name?: string, trackedFolders: TrackedFolderView[] = [], repositoryKey?: string): Promise<ActionResult> {
  return Client.createProject(envId, path, name ?? null, trackedFolders, repositoryKey);
}

export const pickLocalFolder = (title: string): Promise<string | null> => Client.pickFolder(title);

export function cloneProject(envId: string, remote: string, destination: string, title: string, trackedFolders: TrackedFolderView[] = []): Promise<ActionResult> {
  return Client.startProjectClone(envId, remote, destination, title, Date.now(), trackedFolders);
}

export const createNamedProject = (envId: string, name: string, path?: string, trackedFolders: TrackedFolderView[] = []) =>
  Client.createNamedProject(envId, name, path ?? null, trackedFolders);
export const lookupSourceRepository = (envId: string, repository: string) => Client.lookupSourceRepository(envId, repository);
export const browseFolders = (envId: string, partialPath: string) => Client.browseFolders(envId, partialPath);
export const searchSourceRepositories = (envId: string, query: string) => Client.searchSourceRepositories(envId, query);

export function cancelProjectClone(project: ProjectView): Promise<ActionResult> {
  return Client.cancelProjectClone(project.envId, project.projectId);
}

export function retryProjectClone(project: ProjectView): Promise<ActionResult> {
  return Client.retryProjectClone(project.envId, project.projectId);
}

export async function ensureScratchProject(envId: string): Promise<ActionResult> {
  const known = scratchProjectIn(envId)?.projectId;
  const result = known ? { ok: true, id: known } : await Client.ensureScratchProject(envId);
  if (result.ok && result.id && envId === newThreadEnv() && preferredProject() === NO_WORKSPACE) setPreferredProject(result.id);
  return result;
}

function readableTokens(text: string, envId: string): string {
  return plainContextText(text)
    .replace(/\[([^[\]\n]{0,512})\]\(\.\/[^)\s]+\)/g, "$1")
    .replace(/model:([^\s/]+)\/(\S+)/g, (token: string, agentId: string, modelId: string) => {
      const model = modelOf(agentOf(agentId, envId), modelId);
      return model ? modelFamilyName(model) : token;
    })
    .replace(/\s+/g, " ");
}

export function titleFrom(text: string, envId: string): string {
  const line = readableTokens(text.trim().split("\n")[0] ?? "", envId).trim();
  return line.length > 60 ? `${line.slice(0, 57)}...` : line;
}

export const launchKey = (envId: string) => Client.launchKey(envId) ?? undefined;

type ThreadChoice = {
  title: string;
  commandId?: string;
  deferInitial?: boolean;
  hasAttachments: boolean;
  envId: string;
  projectId: string;
  agentId: string;
  mode: PermissionMode;
  model: string;
  effort: string;
  serviceTier: string;
  plan: boolean;
  workspace?: WorkspaceRequest;
};

export async function createThreadFromDraft(choice: ThreadChoice, text: string): Promise<ActionResult & { initialAccepted?: boolean }> {
  if (!text.trim() && !choice.hasAttachments) return { ok: false, code: "emptyMessage" };
  const initialMessage = choice.hasAttachments || choice.deferInitial ? undefined : text;
  const created = await Client.createThreadWithOptions(choice.envId, choice.projectId, choice.agentId, {
    permissionMode: choice.mode,
    interactionMode: choice.plan ? "plan" : "default",
    model: choice.model,
    effort: choice.effort,
    serviceTier: choice.serviceTier,
    title: choice.title,
    commandId: choice.commandId, initialMessage,
    workspace: choice.workspace,
  });
  return { ...created, initialAccepted: !!choice.commandId && initialMessage !== undefined && created.ok };
}

export const stageInitialMessage = ({ envId, threadId }: ThreadRef, launch: string, text: string, title = titleFrom(text, envId), selection?: ModelSelectionView) =>
  Client.stageInitialMessage(envId, threadId, launch, text, title, selection);
