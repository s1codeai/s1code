import {
  Client,
  type ActionResult,
  type ContextReportView,
  type DiffScope,
  type EditorKind,
  type EditorsView,
  type GitCommitsView,
  type GitCommitOptions,
  type GitDiffView,
  type GitRefsView,
  type GitSummaryView,
  type RollbackView,
  type UsageSummaryView,
  type WorkspaceCatalogView,
  type WorkspaceEntriesView,
  type WorkspaceSearchView,
} from "s1-native";
import { LOCAL, type ProjectView, type ThreadView } from "./client";

export type {
  ContextKind,
  ContextReportView,
  ContextSliceView,
  DiffScope,
  DiffStatView,
  EditorKind,
  EditorView,
  EditorsView,
  EntryKind,
  GitActionInfoView,
  GitActionView,
  GitCommitView,
  GitQuickAction,
  GitCommitsView,
  GitDiffFileView,
  GitDiffView,
  GitFileStatus,
  GitRefView,
  GitRefsView,
  GitSummaryView,
  RollbackReason,
  RollbackView,
  SearchHitView,
  ProviderSkillView,
  SkillScope,
  SlashCommandView,
  WorkspaceCatalogView,
  WorkspaceEntriesView,
  WorkspaceEntryView,
  WorkspaceSearchView,
} from "s1-native";

export type GitDiffRequest = {
  scope: DiffScope;
  base?: string;
  commit?: string;
  turnId?: string;
  ignoreWhitespace: boolean;
  path?: string;
};

export async function gitSummary(threadId: string, envId: string = LOCAL): Promise<GitSummaryView> {
  return Client.gitSummary(envId, threadId);
}

export async function gitDiff(threadId: string, request: GitDiffRequest, envId: string = LOCAL): Promise<GitDiffView> {
  return Client.gitDiff(envId, threadId, {
    scope: request.scope,
    base: request.base ?? null,
    commit: request.commit ?? null,
    turnId: request.turnId ?? null,
    ignoreWhitespace: request.ignoreWhitespace,
    path: request.path ?? null,
  });
}

export async function gitRefs(threadId: string, envId: string = LOCAL): Promise<GitRefsView> {
  return Client.gitRefs(envId, threadId);
}

export async function gitCommits(threadId: string, base?: string, envId: string = LOCAL): Promise<GitCommitsView> {
  return Client.gitCommits(envId, threadId, base ?? null);
}

export async function workspaceEntries(threadId: string, dir: string, envId: string = LOCAL): Promise<WorkspaceEntriesView> {
  return Client.workspaceEntries(envId, threadId, dir);
}

export async function workspaceSearch(
  threadId: string,
  query: string,
  limit: number,
  envId: string = LOCAL,
): Promise<WorkspaceSearchView> {
  return Client.workspaceSearch(envId, threadId, query, limit);
}

export function composerSearch(project: ProjectView, threadId: string | null, query: string): Promise<WorkspaceSearchView> {
  return Client.composerSearch(project.envId, project.projectId, threadId, query);
}

export function workspaceCatalog(project: ProjectView, threadId: string | null, agentId: string): Promise<WorkspaceCatalogView> {
  return Client.workspaceCatalog(project.envId, agentId, project.projectId, threadId);
}

export async function editorList(envId: string = LOCAL): Promise<EditorsView> {
  return Client.editorList(envId);
}

export async function editorOpen(
  threadId: string,
  editor: EditorKind,
  path?: string,
  line?: number,
  envId: string = LOCAL,
): Promise<ActionResult> {
  return Client.editorOpen(envId, threadId, editor, path ?? null, line ?? null);
}

export async function forkThread(parentThreadId: string, title?: string, envId: string = LOCAL): Promise<ActionResult> {
  return Client.forkThread(envId, parentThreadId, title ?? null);
}

export async function rollbackCheckpoint(threadId: string, turnId: string, restoreFiles: boolean, envId: string = LOCAL): Promise<RollbackView> {
  return Client.rollbackCheckpoint(envId, threadId, turnId, restoreFiles);
}

export async function usageSummary(since: number, bucketStarts: number[], historyStarts: number[]): Promise<UsageSummaryView> {
  return Client.usageSummary(LOCAL, since, historyStarts[0] ?? null, bucketStarts, historyStarts);
}

export async function threadContext(threadId: string, envId: string = LOCAL): Promise<ContextReportView> {
  return Client.threadContext(envId, threadId);
}

export const gitActionInfo = (thread: ThreadView) => Client.gitActionInfo(thread.envId, thread.threadId);
export const gitCommit = (thread: ThreadView, options: GitCommitOptions) => Client.gitCommit(thread.envId, thread.threadId, options);
export const gitCommitMessage = (thread: ThreadView, filePaths: string[]) => Client.gitCommitMessage(thread.envId, thread.threadId, filePaths);
export const gitPull = (thread: ThreadView) => Client.gitPull(thread.envId, thread.threadId);

export const gitPush = (thread: ThreadView, expectedBranch: string | null | undefined, confirmDefault: boolean, confirmedDestination?: string) =>
  Client.gitPush(thread.envId, thread.threadId, expectedBranch ?? null, confirmDefault, confirmedDestination ?? null);
