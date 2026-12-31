import { Client } from "s1-native";
import { eachEnvironment } from "./session";
import type { EditorKind, GitAutoPullView, GitStackedActionOptions, GitDiffOptions, HistoryLanesView, ProjectView, PublishRepositoryOptions, ThreadRef, ThreadView, UsageView } from "./types";

export const gitSummary = (thread: ThreadRef) => Client.gitSummary(thread.envId, thread.threadId);
export const recentGitDiff = (key: string) => Client.recentGitDiff(key);
export const gitDiff = (thread: ThreadRef, options: GitDiffOptions) => Client.gitDiff(thread.envId, thread.threadId, options);
export const gitHistory = (thread: ThreadRef, cursor: string | null, previous: HistoryLanesView | null, count: number) =>
  Client.gitHistory(thread.envId, thread.threadId, cursor, previous, count);
export const gitRefs = (thread: ThreadRef) => Client.gitRefs(thread.envId, thread.threadId);
export const knownBranches = (thread: ThreadRef, query: string) => Client.knownBranches(thread.envId, thread.threadId, query) ?? undefined;
export const knownProjectBranches = (project: ProjectView, query: string) => Client.knownProjectBranches(project.envId, project.projectId, query) ?? undefined;
export const loadBranchPicker = (thread: ThreadRef, query: string, more: boolean, refresh: boolean) =>
  Client.branchPickerLoad(thread.envId, thread.threadId, query, more, refresh);
export const pickBranch = (thread: ThreadRef, name: string, create: boolean) =>
  Client.branchPickerSelect(thread.envId, thread.threadId, name, create);
export const loadProjectBranches = (project: ProjectView, query: string, more: boolean, refresh: boolean) =>
  Client.projectBranchPickerLoad(project.envId, project.projectId, query, more, refresh);
export const pickProjectBranch = (project: ProjectView, name: string, create: boolean) =>
  Client.projectBranchPickerSelect(project.envId, project.projectId, name, create);
export const gitCommits = (thread: ThreadRef, base?: string) => Client.gitCommits(thread.envId, thread.threadId, base ?? null);

export const refreshGitStatus = (thread: ThreadRef) => Client.refreshGitStatus(thread.envId, thread.threadId);
export const gitActionInfo = (thread: ThreadView) => Client.gitActionInfo(thread.envId, thread.threadId);
export const vcsInit = (envId: string, cwd: string) => Client.vcsInit(envId, cwd);
export const publishRepositoryPreview = (envId: string, repository: string) => Client.publishRepositoryPreview(envId, repository);
export const publishRepository = (envId: string, cwd: string, options: PublishRepositoryOptions) =>
  Client.publishRepository(envId, cwd, options);
export const gitRunStackedAction = (thread: ThreadView, options: Omit<GitStackedActionOptions, "projectId">) =>
  Client.gitRunStackedAction(thread.envId, thread.threadId, {
    ...options, projectId: thread.projectId,
  });
export const gitCommitMessage = (thread: ThreadView, filePaths: string[]) => Client.gitCommitMessage(thread.envId, thread.threadId, filePaths);
export const gitPull = (thread: ThreadView) => Client.gitPull(thread.envId, thread.threadId);
export const onGitAutoPull = (listener: (envId: string, pull: GitAutoPullView) => void) =>
  eachEnvironment((envId) => Client.onGitAutoPull(envId, (pull) => listener(envId, pull)));
export const newGitActionId = (envId: string) => Client.newGitActionId(envId);
export const gitProgress = (thread: ThreadRef) => Client.gitProgress(thread.envId, thread.threadId);
export const onGitProgress = (thread: ThreadRef, listener: Parameters<typeof Client.onGitProgress>[2]) =>
  Client.onGitProgress(thread.envId, thread.threadId, listener);

export const recentDirectory = (key: string) => Client.recentDirectory(key);
export const workspaceEntries = (thread: ThreadRef, dir: string, key: string) => Client.workspaceEntries(thread.envId, thread.threadId, dir, key);
export const workspaceSearch = (thread: ThreadRef, query: string, limit: number) =>
  Client.workspaceSearch(thread.envId, thread.threadId, query, limit);
export const composerSearch = (project: ProjectView, threadId: string | null, query: string) =>
  Client.composerSearch(project.envId, project.projectId, threadId, query);
export const recentWorkspaceCatalog = (project: ProjectView, threadId: string | null, agentId: string) =>
  Client.recentWorkspaceCatalog(project.envId, agentId, project.projectId, threadId);
export const workspaceCatalog = (project: ProjectView, threadId: string | null, agentId: string) =>
  Client.workspaceCatalog(project.envId, agentId, project.projectId, threadId);

export const editorList = (envId: string) => Client.editorList(envId);
export const editorOpen = (thread: ThreadRef, editor: EditorKind, path?: string, line?: number) =>
  Client.editorOpen(thread.envId, thread.threadId, editor, path ?? null, line ?? null);

export const forkThread = (parent: ThreadRef, title?: string) => Client.forkThread(parent.envId, parent.threadId, title ?? null);
export const rollbackCheckpoint = (thread: ThreadRef, turnId: string, restoreFiles: boolean) =>
  Client.rollbackCheckpoint(thread.envId, thread.threadId, turnId, restoreFiles);
export const threadContext = (thread: ThreadRef) => Client.threadContext(thread.envId, thread.threadId);
export const refreshUsageLimits = (envId: string, fresh: boolean) => Client.refreshUsageLimits(envId, fresh);
export const usageSummary = (envIds: string[], since: number, bucketStarts: number[], historyStarts: number[], progress: (view: UsageView) => void) =>
  Client.usageSummary(envIds, since, historyStarts[0] ?? null, bucketStarts, historyStarts, progress);
