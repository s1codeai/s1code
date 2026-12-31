import { computed } from "nsh";
import { allThreads, allThreadsOf, isScratchThread, parentOf, projectGroups, projectKey, scratchProjects, threadKey } from "../../store/session";
import type { ThreadRef, ThreadView } from "../../store/types";
import { collapsedFolders, listed, passesFilter, sidebarView, sortRoots, sortThreads, workstreamPlace } from "./view";

const rootsOf = (threads: ThreadView[]) => sortRoots(listed(threads).filter((thread) => !parentOf(thread)));

function roots(threads: ThreadView[]) {
  const { projects, chats } = rootsOf(threads);
  return workstreamPlace() === "section" ? chats : [...projects, ...chats];
}

const sidebarOrder = computed(() => {
  const pinned = sortThreads(allThreads().filter((thread) => thread.pinned && !parentOf(thread) && passesFilter(thread)), "pinned");
  const middle = sidebarView().grouping === "workspace"
    ? projectGroups().flatMap((group) => roots(group.members.flatMap(allThreadsOf)))
    : roots(allThreads().filter((thread) => !isScratchThread(thread)));
  const section = workstreamPlace() === "section" ? rootsOf(allThreads()).projects : [];
  return [...pinned, ...section, ...middle, ...roots(scratchProjects().flatMap(allThreadsOf))];
});

function inFoldedFolder(thread: ThreadView): boolean {
  if (sidebarView().grouping !== "workspace" || thread.pinned) return false;
  const key = projectKey(thread);
  const group = projectGroups().find((candidate) => candidate.members.some((project) => projectKey(project) === key));
  return group !== undefined && collapsedFolders().has(group.key);
}

export function threadsAfter(thread: ThreadRef): ThreadRef[] {
  const order = sidebarOrder();
  const key = threadKey(thread);
  const index = order.findIndex((row) => threadKey(row) === key);
  const rest = [...order.slice(index + 1), ...order.slice(0, Math.max(index, 0))].filter((row) => threadKey(row) !== key);
  return [...rest.filter((row) => !inFoldedFolder(row)), ...rest.filter(inFoldedFolder)]
    .map(({ envId, threadId }) => ({ envId, threadId }));
}
