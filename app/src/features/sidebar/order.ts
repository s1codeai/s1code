import { computed } from "nsh";
import { allThreads, allThreadsOf, isScratchThread, projectGroups, projectKey, scratchProjects, threadKey } from "../../store/session";
import type { ThreadRef, ThreadView } from "../../store/types";
import { collapsedFolders, listed, passesFilter, sidebarView, sortThreads } from "./view";

const roots = (threads: ThreadView[]) => sortThreads(listed(threads).filter((thread) => !thread.parentThreadId));

const sidebarOrder = computed(() => {
  const pinned = sortThreads(allThreads().filter((thread) => thread.pinned && !thread.parentThreadId && passesFilter(thread)), "pinned");
  const middle = sidebarView().grouping === "workspace"
    ? projectGroups().flatMap((group) => roots(group.members.flatMap(allThreadsOf)))
    : roots(allThreads().filter((thread) => !isScratchThread(thread)));
  return [...pinned, ...middle, ...roots(scratchProjects().flatMap(allThreadsOf))];
});

export function threadsAfter(thread: ThreadRef): ThreadRef[] {
  const order = sidebarOrder();
  const key = threadKey(thread);
  const index = order.findIndex((row) => threadKey(row) === key);
  return [...order.slice(index + 1), ...order.slice(0, Math.max(index, 0))]
    .filter((row) => threadKey(row) !== key)
    .map(({ envId, threadId }) => ({ envId, threadId }));
}

export function openFolderOf(thread: ThreadView) {
  const key = projectKey(thread);
  const group = projectGroups().find((candidate) => candidate.members.some((project) => projectKey(project) === key));
  if (group && collapsedFolders().has(group.key)) {
    collapsedFolders.update((current) => new Set([...current].filter((place) => place !== group.key)));
  }
}
