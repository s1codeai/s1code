import { batch, computed, signal } from "nsh";
import { watch } from "../../lib/reactive";
import { catalogReady, environmentOf, parentOf, threadOf } from "../../store/session";
import { currentEnvId, currentThreadId, draftSession, forgePage, isComposingNew, openThread, startNewThread } from "../../store/selection";
import { returnToNewChat } from "../newthread/drafts";
import { isNarrow, isWide } from "../../ui/layout";
import { dismissResult } from "../../ui/Result";
import { openedReview } from "../forge/targets";
import { setSidebarCollapsed, sidebarCollapsed } from "../sidebar/view";
import { back, canGoBack, canGoForward, current, emptyHistory, forward, push, type History, type Place } from "./history";
import { drawerOpen, setDrawerOpen, setSettingsOpen, settingsOpen } from "../../shared/dialogs";
import { hasWorkbench, openSideChat } from "../../shared/panes";
import { showAsk } from "../../shared/projectPanel";
import type { ReviewScope, ThreadView } from "../../store/types";

const history = signal<History>(emptyHistory);

function exists(place: Place): boolean {
  return place.kind !== "thread" || threadOf(place.threadId, place.envId) !== undefined;
}

function here(): Place | null {
  const page = forgePage();
  if (page) return { kind: "forge", page, opened: openedReview() };
  const threadId = currentThreadId();
  const envId = currentEnvId();
  if (threadId !== null && envId !== null) return { kind: "thread", envId, threadId };
  return isComposingNew() ? { kind: "new", session: draftSession() } : null;
}

export function trackPlace() {
  watch(here, (place) => {
    if (place) history.update((value) => push(value, place));
  });
}

export function trackRemovedMachines() {
  const removed = computed(() => {
    const envId = currentEnvId();
    return envId !== null && catalogReady() && !environmentOf(envId);
  });
  watch(removed, (gone) => { if (gone) startNewThread(); });
}

function visit(next: History | null) {
  if (!next || settingsOpen()) return;
  const place = current(next);
  if (!place) return;
  history.set(next);
  if (place.kind === "thread") openThread(place.threadId, place.envId);
  else if (place.kind === "forge") {
    batch(() => {
      openedReview.set(place.opened ?? null);
      forgePage.set(place.page);
    });
  }
  else returnToNewChat(place.session);
}

export const canBack = () => !settingsOpen() && canGoBack(history(), exists);
export const canForward = () => !settingsOpen() && canGoForward(history(), exists);
export const goBack = () => visit(back(history(), exists));
export const goForward = () => visit(forward(history(), exists));

export function revealThread(thread: ThreadView) {
  dismissResult();
  const owner = parentOf(thread);
  const parent = owner && threadOf(owner.threadId, owner.envId);
  if (!parent || parent.archived) {
    openThread(thread.threadId, thread.envId);
    if (thread.workstream) showAsk(thread);
    return;
  }
  openSideChat(thread.threadId, thread.envId, parent.threadId, parent.envId);
  if (hasWorkbench(parent) && currentThreadId() !== parent.threadId) openThread(parent.threadId, parent.envId);
}

export const sidebarShown = () => (isNarrow() ? drawerOpen() : !sidebarCollapsed());

export function toggleSidebar() {
  if (settingsOpen()) return;
  if (isNarrow()) setDrawerOpen(!drawerOpen());
  else setSidebarCollapsed(!sidebarCollapsed());
}

export function openForgePage(page: ReviewScope) {
  setSettingsOpen(false);
  setDrawerOpen(false);
  batch(() => {
    if (!isWide() && !forgePage()) openedReview.set(null);
    forgePage.set(page);
  });
}

export function leaveForgePage() {
  const outside = back(history(), (place) => place.kind !== "forge" && exists(place));
  if (outside && !settingsOpen()) visit(outside);
  else forgePage.set(null);
}
