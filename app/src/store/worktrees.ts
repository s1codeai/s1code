import { signal } from "nsh";
import { Client } from "s1-native";
import { eachEnvironment, LOCAL, settings } from "./session";
import type { ThreadView, WorktreeBulkEntryView, WorktreeCleanupReportView, WorktreeCleanupRulesView, WorktreeDiskPressureView } from "./types";

function perEnvironment<T>() {
  const store = signal<Record<string, T>>({});
  return {
    all: () => store(),
    put(envId: string, value: T | null | undefined) {
      const next = { ...store() };
      if (value) next[envId] = value;
      else delete next[envId];
      store.set(next);
    },
  };
}

const diskPressure = perEnvironment<WorktreeDiskPressureView>();
const cleanupReports = perEnvironment<WorktreeCleanupReportView>();

eachEnvironment((envId) => {
  const stops = [
    Client.onWorktreeDiskPressure(envId, (pressure) => diskPressure.put(envId, pressure)),
    Client.onWorktreeCleanup(envId, (report) => cleanupReports.put(envId, report)),
  ];
  return () => {
    for (const stop of stops) stop();
    diskPressure.put(envId, null);
    cleanupReports.put(envId, null);
  };
});

export const worktreeDiskPressures = () => Object.entries(diskPressure.all()).map(([envId, pressure]) => ({ envId, pressure }));
export const worktreeCleanupReportIn = (envId: string) => cleanupReports.all()[envId] ?? null;
export const worktreeCleanupReport = () => worktreeCleanupReportIn(LOCAL);

export const managedWorktrees = (refreshSizes = false) => Client.managedWorktrees(LOCAL, refreshSizes);
export const removeWorktree = (path: string, envId: string) => Client.removeWorktree(envId, path);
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
