import { signal } from "nsh";
import { Client, type WorktreeBulkEntryView, type WorktreeCleanupReportView, type WorktreeCleanupRulesView, type WorktreeDiskPressureView } from "s1-native";
import { LOCAL, settings, type ThreadView } from "./client";

export type {
  ManagedWorktreeView,
  WorktreeCleanupCause,
  WorktreeCacheReportView,
  WorktreeBulkEntryView,
  WorktreeRemovalView,
  WorktreeCleanupReportView,
  WorktreeCleanupRulesView,
  WorktreeKeepWhen,
  WorktreeListView,
  WorktreeProtection,
  WorktreeRemovalOutcome,
  WorktreeRecovery,
} from "s1-native";

export const worktreeDiskPressure = signal<WorktreeDiskPressureView | null>(null);
Client.onWorktreeDiskPressure(LOCAL, (pressure) => worktreeDiskPressure.set(pressure ?? null));

export const worktreeCleanupReport = signal<WorktreeCleanupReportView | null>(null);
Client.onWorktreeCleanup(LOCAL, (report) => worktreeCleanupReport.set(report ?? null));

export const managedWorktrees = (refreshSizes = false) => Client.managedWorktrees(LOCAL, refreshSizes);
export const removeWorktree = (path: string) => Client.removeWorktree(LOCAL, path);
export const previewBulkWorktrees = (projectId: string) => Client.previewBulkWorktrees(LOCAL, projectId);
export const removeBulkWorktrees = (projectId: string, entries: WorktreeBulkEntryView[]) => Client.removeBulkWorktrees(LOCAL, projectId, entries);
export const clearWorktreeCaches = (path?: string, projectId?: string) => Client.clearWorktreeCaches(LOCAL, path, projectId);
export const runWorktreeCleanup = () => Client.runWorktreeCleanup(LOCAL);
export const saveWorktreeCleanup = (patch: Partial<WorktreeCleanupRulesView>) =>
  Client.updateWorktreeCleanup(LOCAL, { ...settings().worktreeCleanup, ...patch });

export const moveToWorktree = (thread: ThreadView) => Client.moveToWorktree(thread.envId, thread.threadId);

export const restoreWorktree = (thread: ThreadView) => Client.restoreWorktree(thread.envId, thread.threadId);

export const cancelSetup = (thread: ThreadView) => Client.cancelSetup(thread.envId, thread.threadId);
export const retrySetup = (thread: ThreadView) => Client.retrySetup(thread.envId, thread.threadId);
export const useLocalCheckout = (thread: ThreadView) => Client.useLocalCheckout(thread.envId, thread.threadId);
