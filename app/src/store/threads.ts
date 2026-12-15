import { Client, type AttachOutcome, type ImageInput } from "s1-native";
import { Picker } from "nsh";
import { currentEnvId, currentThreadId, openThread, preferredProject, setNewThreadTarget, setPreferredProject, startNewThread } from "./selection";
import { modelFamilyName, modelOf } from "./models";
import { agentOf, LOCAL, NO_WORKSPACE, settings } from "./session";
import type { ActionResult, AgentView, AnswerView, ApprovalView, Decision, MessageOptions, ModelSelectionView, PermissionMode, ProjectView, PullRequestCheckoutMode, PullRequestMergeMethod, PullRequestPanelTab, PullRequestView, SecretValueView, StackPinView, ThreadIssueView, ThreadRef, ThreadView, WorkspaceRequest } from "./types";

export const composerDrafts = {
  key: (envId: string, threadId: string) => Client.draftKey(envId, threadId),
  restore: (json: string) => Client.draftsRestore(json),
  snapshot: () => Client.draftsSnapshot(),
  text: (threadId: string) => Client.draftText(threadId),
  setText: (threadId: string, text: string) => Client.draftSetText(threadId, text),
  addContext: (threadId: string, record: object) => Client.draftAddContext(threadId, JSON.stringify(record)),
  referenceOffsets: (threadId: string, text: string) => Client.draftReferenceOffsets(threadId, text),
  context: (threadId: string, text: string) => Client.draftContext(threadId, text),
  newThreadKey: (envId: string, checkout?: string) => Client.newThreadDraftKey(envId, checkout),
  attachments: (key: string) => Client.draftAttachments(key),
  removeAttachment: (key: string, attachmentId: string) => Client.draftRemoveAttachment(key, attachmentId),
  attachImages: (envId: string, key: string, images: ImageInput[]) => Client.draftAttachImages(envId, key, images),
  attachFiles: (envId: string, key: string, uris: string[]) => Client.draftAttachFiles(envId, key, uris),
  pickImages: async (envId: string, key: string): Promise<AttachOutcome> => {
    const picked = await Picker.pickImages({ multiple: true });
    const images = await Promise.all(picked.map(async ({ file }) => ({ name: file.name, mime: file.type, data: new Uint8Array(await file.arrayBuffer()) })));
    return images.length ? Client.draftAttachImages(envId, key, images) : { added: 0, rejected: [], code: null };
  },
};

export const attachmentImageRead = (envId: string, threadId: string | null, attachmentId: string) =>
  Client.attachmentImageRead(envId, threadId, attachmentId);

export const plainContextText = (text: string) => text.includes("s1-context:") ? Client.plainContextText(text) : text;
export const revealPath = (path: string) => Client.revealPath(path);

export const renameProject = (project: ProjectView, name: string) => Client.renameProject(project.envId, project.projectId, name);
export const setProjectAgent = (project: ProjectView, agentId: string) => Client.setProjectAgent(project.envId, project.projectId, agentId);
export const setProjectSparsePatterns = (project: ProjectView, path: string | null) =>
  Client.setProjectSparsePatterns(project.envId, project.projectId, path);
export const removeProject = (project: ProjectView) => Client.removeProject(project.envId, project.projectId);
export const projectWorktreeOptions = (project: ProjectView) => Client.projectWorktreeOptions(project.envId, project.projectId);

export const restoreThread = (thread: ThreadView) => Client.setArchived(thread.envId, thread.threadId, false);
export const setPinned = (thread: ThreadView, pinned: boolean) => Client.setPinned(thread.envId, thread.threadId, pinned);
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
  settings();
  return Client.preferredPullRequestMergeMethod(thread.envId, thread.projectId, allowed, current, lastSelected);
}

export const mergePullRequest = (thread: ThreadRef, pr: PullRequestView, method: PullRequestMergeMethod, head: string, version: string, pin?: StackPinView) =>
  Client.mergePullRequest(thread.envId, thread.threadId, pullRequestKey(pr), method, head, version, pin);
export const markPullRequestReady = (thread: ThreadRef, pr: PullRequestView, version: string) =>
  Client.markPullRequestReady(thread.envId, thread.threadId, pullRequestKey(pr), version);
export const setThreadPlan = (thread: ThreadView, plan: boolean) =>
  Client.setInteractionMode(thread.envId, thread.threadId, plan ? "plan" : "default");

export const updateModel = (envId: string, threadId: string, choice: ModelSelectionView) =>
  Client.updateThreadModel(envId, threadId, choice);
export const updatePermission = (envId: string, threadId: string, mode: PermissionMode) => Client.updateThread(envId, threadId, mode);
export const cancelRun = (envId: string, threadId: string) => Client.cancelRun(envId, threadId);
export const answerQuestion = (envId: string, threadId: string, requestId: string, answers: AnswerView[]) =>
  Client.answerQuestion(envId, threadId, requestId, answers);
export const secretReady = (envId: string, threadId: string, itemId: string, values: SecretValueView[]) => Client.secretReady(envId, threadId, itemId, values);
export const answerSecret = (envId: string, threadId: string, itemId: string, values: SecretValueView[]) =>
  Client.answerSecret(envId, threadId, itemId, values);
export const declineSecret = (envId: string, threadId: string, itemId: string) => Client.declineSecret(envId, threadId, itemId);
export const resolveApproval = (approval: ApprovalView, decision: Decision) =>
  Client.resolvePermission(approval.envId, approval.requestId, decision);

export const workspaceImageRead = (envId: string, threadId: string, path: string) => Client.workspaceImageRead(envId, threadId, path);
export const recentHtml = (key: string) => Client.recentHtml(key);
export const htmlRenderRead = (envId: string, threadId: string, attachmentId: string, key: string) =>
  Client.htmlRenderRead(envId, threadId, attachmentId, key);
export const toolOutputImageRead = (envId: string, threadId: string, itemId: string, index: number) =>
  Client.toolOutputImageRead(envId, threadId, itemId, index);
export const recentFile = (key: string) => Client.recentFile(key);
export const workspaceFileRead = (thread: ThreadRef, path: string, key?: string) => Client.workspaceFileRead(thread.envId, thread.threadId, path, key);

export function sendMessage(
  envId: string,
  threadId: string,
  text: string,
  options: Partial<Omit<MessageOptions, "titleSeed">> = {},
): Promise<ActionResult> {
  const { draftContext = composerDrafts.context(composerDrafts.key(envId, threadId), text), withAttachments = false, freshContext = false, followUp } = options;
  return Client.sendMessage(envId, threadId, text, { freshContext, draftContext, withAttachments, titleSeed: titleFrom(text, envId), followUp });
}

export function switchAgent(thread: ThreadView, agent: AgentView, mode: PermissionMode, choice: ModelSelectionView) {
  const interaction = agent.capabilities.plan ? thread.interactionMode : "default";
  return Client.switchAgent(thread.envId, thread.threadId, mode, interaction, choice);
}

export async function implementPlan(thread: ThreadView, text: string): Promise<ActionResult> {
  if (thread.interactionMode === "plan") {
    const result = await Client.setInteractionMode(thread.envId, thread.threadId, "default");
    if (!result.ok) return result;
  }
  return Client.sendMessage(thread.envId, thread.threadId, text, { freshContext: false, withAttachments: false });
}

export async function archiveThread(thread: ThreadView): Promise<ActionResult> {
  const wasCurrent = currentThreadId() === thread.threadId && currentEnvId() === thread.envId;
  const result = await Client.setArchived(thread.envId, thread.threadId, true);
  if (result.ok && wasCurrent) startNewThread();
  return result;
}

export async function deleteThread(thread: ThreadView): Promise<ActionResult> {
  const result = await Client.deleteThread(thread.envId, thread.threadId);
  if (result.ok && currentThreadId() === thread.threadId) startNewThread();
  return result;
}

export async function addProjectAt(path: string, envId: string): Promise<ActionResult> {
  const result = await Client.createProject(envId, path);
  if (result.ok && result.id) setNewThreadTarget({ envId, projectId: result.id });
  return result;
}

export async function addProject(title: string): Promise<ActionResult | null> {
  const path = await Client.pickFolder(title);
  return path ? addProjectAt(path, LOCAL) : null;
}

export function cloneProject(envId: string, remote: string, destination: string, title: string): Promise<ActionResult> {
  return Client.startProjectClone(envId, remote, destination, title, Date.now());
}

export const createNamedProject = (envId: string, name: string) => Client.createNamedProject(envId, name);
export const lookupSourceRepository = (envId: string, repository: string) => Client.lookupSourceRepository(envId, repository);

export function cancelProjectClone(project: ProjectView): Promise<ActionResult> {
  return Client.cancelProjectClone(project.envId, project.projectId);
}

export function retryProjectClone(project: ProjectView): Promise<ActionResult> {
  return Client.retryProjectClone(project.envId, project.projectId);
}

export async function ensureScratchProject(envId: string): Promise<ActionResult> {
  const result = await Client.ensureScratchProject(envId);
  if (result.ok && result.id && preferredProject() === NO_WORKSPACE) setPreferredProject(result.id);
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

function titleFrom(text: string, envId: string): string {
  const line = readableTokens(text.trim().split("\n")[0] ?? "", envId).trim();
  return line.length > 60 ? `${line.slice(0, 57)}...` : line;
}

type ThreadChoice = {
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

export async function createThreadFromDraft(choice: ThreadChoice, text: string): Promise<ActionResult> {
  const attachments = composerDrafts.attachments(composerDrafts.newThreadKey(choice.envId, choice.workspace?.pullRequestCheckout?.pullRequest.url));
  if (!text.trim() && !attachments.length) return { ok: false, code: "emptyMessage" };
  const created = await Client.createThreadWithOptions(choice.envId, choice.projectId, choice.agentId, {
    permissionMode: choice.mode,
    interactionMode: choice.plan ? "plan" : "default",
    model: choice.model,
    effort: choice.effort,
    serviceTier: choice.serviceTier,
    title: titleFrom(text, choice.envId),
    initialMessage: attachments.length ? undefined : text,
    workspace: choice.workspace,
  });
  if (created.ok && created.id) setPreferredProject(choice.projectId);
  return created;
}

export async function sendInitialMessage(envId: string, threadId: string, text: string, checkout?: string): Promise<ActionResult> {
  const sent = await Client.sendInitialMessage(envId, threadId, text, titleFrom(text, envId), checkout);
  if (sent.ok) openThread(threadId, envId);
  return sent;
}
