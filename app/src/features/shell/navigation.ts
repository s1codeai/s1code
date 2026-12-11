import { signal } from "nsh";
import { watch } from "../../lib/reactive";
import { allThreads, threads } from "../../store/session";
import { currentEnvId, currentThreadId, forgePage, isComposingNew, openThread, startNewThread } from "../../store/selection";
import { isNarrow } from "../../ui/layout";
import { setSidebarCollapsed, sidebarCollapsed } from "../sidebar/view";
import { back, canGoBack, canGoForward, current, emptyHistory, forward, push, type History, type Place } from "./history";
import { drawerOpen, setDrawerOpen, setSettingsOpen, settingsOpen } from "../../shared/dialogs";
import { openSideChat } from "../../shared/panes";
import type { ForgeListKind, ThreadView } from "../../store/types";

const history = signal<History>(emptyHistory);

function exists(place: Place): boolean {
  return place.kind !== "thread" || allThreads().some((thread) => thread.threadId === place.threadId && thread.envId === place.envId);
}

function here(): Place | null {
  const page = forgePage();
  if (page) return { kind: "forge", page };
  const threadId = currentThreadId();
  const envId = currentEnvId();
  if (threadId !== null && envId !== null) return { kind: "thread", envId, threadId };
  return isComposingNew() ? { kind: "new" } : null;
}

export function trackPlace() {
  watch(here, (place) => {
    if (place) history.update((value) => push(value, place));
  });
}

function visit(next: History | null) {
  if (!next || settingsOpen()) return;
  const place = current(next);
  if (!place) return;
  history.set(next);
  if (place.kind === "thread") openThread(place.threadId, place.envId);
  else if (place.kind === "forge") forgePage.set(place.page);
  else startNewThread();
}

export const canBack = () => !settingsOpen() && canGoBack(history(), exists);
export const canForward = () => !settingsOpen() && canGoForward(history(), exists);
export const goBack = () => visit(back(history(), exists));
export const goForward = () => visit(forward(history(), exists));

export function revealThread(thread: ThreadView) {
  const parentId = thread.parentThreadId;
  const parent = parentId ? threads().find((candidate) => candidate.threadId === parentId && candidate.envId === thread.envId) : undefined;
  if (!parent) {
    openThread(thread.threadId, thread.envId);
    return;
  }
  openSideChat(thread.threadId, thread.envId, parent.threadId);
  if (currentThreadId() !== parent.threadId) openThread(parent.threadId, parent.envId);
}

export const sidebarShown = () => (isNarrow() ? drawerOpen() : !sidebarCollapsed());

export function toggleSidebar() {
  if (settingsOpen()) return;
  if (isNarrow()) setDrawerOpen(!drawerOpen());
  else setSidebarCollapsed(!sidebarCollapsed());
}


export function openForgePage(page: ForgeListKind) {
  setSettingsOpen(false);
  setDrawerOpen(false);
  forgePage.set(page);
}

export function leaveForgePage() {
  if (canBack()) goBack();
  else forgePage.set(null);
}
