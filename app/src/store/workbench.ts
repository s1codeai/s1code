import { Client } from "s1-native";
import { LOCAL } from "./session";
import type { EditorKind, GitCommitOptions, GitDiffOptions, ProjectView, ThreadRef, ThreadView } from "./types";

export const gitSummary = (thread: ThreadRef) => Client.gitSummary(thread.envId, thread.threadId);
export const gitDiff = (thread: ThreadRef, options: GitDiffOptions) => Client.gitDiff(thread.envId, thread.threadId, options);
export const gitRefs = (thread: ThreadRef) => Client.gitRefs(thread.envId, thread.threadId);
export const gitCommits = (thread: ThreadRef, base?: string) => Client.gitCommits(thread.envId, thread.threadId, base ?? null);

export const refreshGitStatus = (thread: ThreadRef) => Client.refreshGitStatus(thread.envId, thread.threadId);
export const gitActionInfo = (thread: ThreadView) => Client.gitActionInfo(thread.envId, thread.threadId);
export const gitCommit = (thread: ThreadView, options: GitCommitOptions) => Client.gitCommit(thread.envId, thread.threadId, options);
export const gitCommitMessage = (thread: ThreadView, filePaths: string[]) => Client.gitCommitMessage(thread.envId, thread.threadId, filePaths);
export const gitPull = (thread: ThreadView) => Client.gitPull(thread.envId, thread.threadId);
export const gitPush = (thread: ThreadView, expectedBranch: string | null | undefined, confirmDefault: boolean, confirmedDestination?: string, actionId?: string) =>
  Client.gitPush(thread.envId, thread.threadId, expectedBranch ?? null, confirmDefault, confirmedDestination ?? null, actionId ?? null);
export const newGitActionId = () => Client.newGitActionId();
export const gitProgress = (thread: ThreadRef) => Client.gitProgress(thread.envId, thread.threadId);
export const onGitProgress = (thread: ThreadRef, listener: Parameters<typeof Client.onGitProgress>[2]) =>
  Client.onGitProgress(thread.envId, thread.threadId, listener);

export const workspaceEntries = (thread: ThreadRef, dir: string) => Client.workspaceEntries(thread.envId, thread.threadId, dir);
export const workspaceSearch = (thread: ThreadRef, query: string, limit: number) =>
  Client.workspaceSearch(thread.envId, thread.threadId, query, limit);
export const composerSearch = (project: ProjectView, threadId: string | null, query: string) =>
  Client.composerSearch(project.envId, project.projectId, threadId, query);
export const workspaceCatalog = (project: ProjectView, threadId: string | null, agentId: string) =>
  Client.workspaceCatalog(project.envId, agentId, project.projectId, threadId);

export const editorList = (envId: string = LOCAL) => Client.editorList(envId);
export const editorOpen = (thread: ThreadRef, editor: EditorKind, path?: string, line?: number) =>
  Client.editorOpen(thread.envId, thread.threadId, editor, path ?? null, line ?? null);

export const forkThread = (parent: ThreadRef, title?: string) => Client.forkThread(parent.envId, parent.threadId, title ?? null);
export const rollbackCheckpoint = (thread: ThreadRef, turnId: string, restoreFiles: boolean) =>
  Client.rollbackCheckpoint(thread.envId, thread.threadId, turnId, restoreFiles);
export const threadContext = (thread: ThreadRef) => Client.threadContext(thread.envId, thread.threadId);
export const usageSummary = (since: number, bucketStarts: number[], historyStarts: number[]) =>
  Client.usageSummary(LOCAL, since, historyStarts[0] ?? null, bucketStarts, historyStarts);
