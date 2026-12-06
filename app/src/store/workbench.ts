import { Client } from "s1-native";
import { LOCAL } from "./session";
import type { EditorKind, GitCommitOptions, GitDiffOptions, ProjectView, ThreadView } from "./types";

export const gitSummary = (threadId: string, envId: string = LOCAL) => Client.gitSummary(envId, threadId);
export const gitDiff = (threadId: string, options: GitDiffOptions, envId: string = LOCAL) => Client.gitDiff(envId, threadId, options);
export const gitRefs = (threadId: string, envId: string = LOCAL) => Client.gitRefs(envId, threadId);
export const gitCommits = (threadId: string, base?: string, envId: string = LOCAL) => Client.gitCommits(envId, threadId, base ?? null);

export const gitActionInfo = (thread: ThreadView) => Client.gitActionInfo(thread.envId, thread.threadId);
export const gitCommit = (thread: ThreadView, options: GitCommitOptions) => Client.gitCommit(thread.envId, thread.threadId, options);
export const gitCommitMessage = (thread: ThreadView, filePaths: string[]) => Client.gitCommitMessage(thread.envId, thread.threadId, filePaths);
export const gitPull = (thread: ThreadView) => Client.gitPull(thread.envId, thread.threadId);
export const gitPush = (thread: ThreadView, expectedBranch: string | null | undefined, confirmDefault: boolean, confirmedDestination?: string) =>
  Client.gitPush(thread.envId, thread.threadId, expectedBranch ?? null, confirmDefault, confirmedDestination ?? null);

export const workspaceEntries = (threadId: string, dir: string, envId: string = LOCAL) => Client.workspaceEntries(envId, threadId, dir);
export const workspaceSearch = (threadId: string, query: string, limit: number, envId: string = LOCAL) =>
  Client.workspaceSearch(envId, threadId, query, limit);
export const composerSearch = (project: ProjectView, threadId: string | null, query: string) =>
  Client.composerSearch(project.envId, project.projectId, threadId, query);
export const workspaceCatalog = (project: ProjectView, threadId: string | null, agentId: string) =>
  Client.workspaceCatalog(project.envId, agentId, project.projectId, threadId);

export const editorList = (envId: string = LOCAL) => Client.editorList(envId);
export const editorOpen = (threadId: string, editor: EditorKind, path?: string, line?: number, envId: string = LOCAL) =>
  Client.editorOpen(envId, threadId, editor, path ?? null, line ?? null);

export const forkThread = (parentThreadId: string, title?: string, envId: string = LOCAL) => Client.forkThread(envId, parentThreadId, title ?? null);
export const rollbackCheckpoint = (threadId: string, turnId: string, restoreFiles: boolean, envId: string = LOCAL) =>
  Client.rollbackCheckpoint(envId, threadId, turnId, restoreFiles);
export const threadContext = (threadId: string, envId: string = LOCAL) => Client.threadContext(envId, threadId);
export const usageSummary = (since: number, bucketStarts: number[], historyStarts: number[]) =>
  Client.usageSummary(LOCAL, since, historyStarts[0] ?? null, bucketStarts, historyStarts);
