import { signal, untracked } from "nsh";
import { allThreads, currentEnvId, currentThreadId, isComposingNew, openThread, startNewThread } from "../../store/client";
import { isNarrow } from "../../ui/layout";
import { setSidebarCollapsed, sidebarCollapsed } from "../sidebar/view";
import { back, canGoBack, canGoForward, current, emptyHistory, forward, push, type History, type Place } from "./history";
import { drawerOpen, setDrawerOpen, settingsOpen } from "./state";

const history = signal<History>(emptyHistory);

function exists(place: Place): boolean {
  return place.kind === "new" || allThreads().some((thread) => thread.threadId === place.threadId && thread.envId === place.envId);
}

function here(): Place | null {
  const threadId = currentThreadId();
  const envId = currentEnvId();
  if (threadId !== null && envId !== null) return { kind: "thread", envId, threadId };
  return isComposingNew() ? { kind: "new" } : null;
}

export function recordPlace() {
  const place = here();
  if (place) untracked(() => history.update((value) => push(value, place)));
}

function visit(next: History | null) {
  if (!next || settingsOpen()) return;
  const place = current(next);
  if (!place) return;
  history.set(next);
  if (place.kind === "thread") openThread(place.threadId, place.envId);
  else startNewThread();
}

export const canBack = () => !settingsOpen() && canGoBack(history(), exists);
export const canForward = () => !settingsOpen() && canGoForward(history(), exists);
export const goBack = () => visit(back(history(), exists));
export const goForward = () => visit(forward(history(), exists));

export function toggleSidebar() {
  if (settingsOpen()) return;
  if (isNarrow()) setDrawerOpen(!drawerOpen());
  else setSidebarCollapsed(!sidebarCollapsed());
}
