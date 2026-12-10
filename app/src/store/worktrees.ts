import { signal } from "nsh";
import { Client } from "s1-native";
import { eachEnvironment, LOCAL, settingsIn } from "./session";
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

export const onWorktreeCleanupIn = (envId: string, receive: (report: WorktreeCleanupReportView | null | undefined) => void) =>
  Client.onWorktreeCleanup(envId, receive);

export const managedWorktrees = (envId: string, refreshSizes = false) => Client.managedWorktrees(envId, refreshSizes);
export const removeWorktree = (path: string, envId: string) => Client.removeWorktree(envId, path);
export const previewBulkWorktrees = (envId: string, projectId: string) => Client.previewBulkWorktrees(envId, projectId);
export const removeBulkWorktrees = (envId: string, projectId: string, entries: WorktreeBulkEntryView[]) => Client.removeBulkWorktrees(envId, projectId, entries);
export const clearWorktreeCaches = (envId: string, path?: string, projectId?: string) => Client.clearWorktreeCaches(envId, path, projectId);
export const runWorktreeCleanup = (envId: string) => Client.runWorktreeCleanup(envId);
export const saveWorktreeCleanup = (envId: string, patch: Partial<WorktreeCleanupRulesView>) =>
  Client.updateWorktreeCleanup(envId, { ...settingsIn(envId).worktreeCleanup, ...patch });

export const moveToWorktree = (thread: ThreadView) => Client.moveToWorktree(thread.envId, thread.threadId);

export const restoreWorktree = (thread: ThreadView) => Client.restoreWorktree(thread.envId, thread.threadId);

export const cancelSetup = (thread: ThreadView) => Client.cancelSetup(thread.envId, thread.threadId);
export const retrySetup = (thread: ThreadView) => Client.retrySetup(thread.envId, thread.threadId);
export const useLocalCheckout = (thread: ThreadView) => Client.useLocalCheckout(thread.envId, thread.threadId);
