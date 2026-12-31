import { signal } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { reportAsync } from "../../shared/feedback";
import { activeWorkbenchPane, hideWorkbench, openWorkbench, workbenchChoice, workbenchOpen, workbenchOwner } from "../../shared/panes";
import { splitFits } from "../../shared/layout";
import { watch } from "../../lib/reactive";
import { currentThread } from "../../store/selection";
import { allThreads, defaultEnvId, isDone, NO_WORKSPACE, threadKey, threadOf } from "../../store/session";
import { supportsWorkstreams, updateWorkstream, type WorkstreamHome } from "../../store/workstreams";
import type { ThreadRef, ThreadView, WorkstreamLookView } from "../../store/types";

export type ProjectSettingsPage = "general" | "brief" | "memory" | "repositories";
const settingsPage = signal<ProjectSettingsPage>("general");
export const projectSettingsPage = () => settingsPage();
export const showProjectSettings = (page: ProjectSettingsPage) => settingsPage.set(page);

const creating = signal<WorkstreamHome | null>(null);
export const newWorkstreamHome = () => creating();
export const closeNewWorkstream = () => creating.set(null);
export const openNewWorkstream = (home?: WorkstreamHome) => creating.set(home ?? { envId: defaultEnvId(), projectId: NO_WORKSPACE });

type DialogKind = "settings" | "look";
const dialog = signal<{ kind: DialogKind; thread: ThreadRef } | null>(null);
export function workstreamDialog(kind: DialogKind): ThreadView | undefined {
  const open = dialog();
  return open?.kind === kind ? threadOf(open.thread.threadId, open.thread.envId) : undefined;
}
export function openWorkstreamDialog(kind: DialogKind, { envId, threadId }: ThreadRef) {
  settingsPage.set("general");
  dialog.set({ kind, thread: { envId, threadId } });
}
export const closeWorkstreamDialog = () => dialog.set(null);

export const setLook = (thread: ThreadRef, look: WorkstreamLookView) => reportAsync(updateWorkstream(thread, { look }));
export const setPaused = (thread: ThreadRef, paused: boolean) => reportAsync(updateWorkstream(thread, { paused }));

export const canCreateIn = (envId: string) => supportsWorkstreams(envId);

export function toggleWorkstreamPanel() {
  if (activeWorkbenchPane()?.kind === "workstream") hideWorkbench();
  else openWorkbench("workstream");
}

export function trackWorkstreamPanel() {
  watch(() => {
    const thread = currentThread();
    return thread?.workstream && !isDone(thread) && splitFits() && workbenchOwner() === threadKey(thread) && !workbenchChoice(thread) && !workbenchOpen();
  }, (unseen) => { if (unseen) openWorkbench("workstream"); });
}

export const childrenOf = (thread: ThreadRef) =>
  allThreads().filter((child) => child.envId === thread.envId && child.parentThreadId === thread.threadId && child.creationSource !== "sideChat");

export const linkOwner = (thread: ThreadView, url: string): ThreadView =>
  [thread, ...(thread.workstream ? childrenOf(thread) : [])].find((entry) => entry.pullRequests.some((pr) => pr.url === url)) ?? thread;

export function deletionNote(thread: ThreadView): string | undefined {
  if (!thread.workstream) return undefined;
  const chats = childrenOf(thread).length;
  return chats ? tn("workstream.deleteWithChats", chats) : t("workstream.deleteBody");
}

export const inProject = (thread: ThreadView) => !!thread.parentThreadId && !!threadOf(thread.parentThreadId, thread.envId)?.workstream;
