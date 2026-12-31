import { signal } from "nsh";
import { threadKey } from "../store/session";
import type { ThreadRef } from "../store/types";

export type ProjectTab = "feed" | "files" | "chats";
export type ProjectPage =
  | { kind: "watch"; watchId?: string }
  | { kind: "routine"; routineId: string }
  | { kind: "memory"; text?: string; shown?: MemoryShown }
  | { kind: "brief" };
export type MemoryShown = "all" | "yours" | "learned";
export type FeedFilter = "all" | "results" | "findings" | "outside";
export type ShelfFilter = "all" | "known" | "made" | "reference";
export type ChatFilter = "open" | "done";
type Filters = { feed: FeedFilter; files: ShelfFilter; chats: ChatFilter };

const start: Filters = { feed: "all", files: "all", chats: "open" };

const tabs = signal<Readonly<Record<string, ProjectTab>>>({});
const pages = signal<Readonly<Record<string, readonly ProjectPage[]>>>({});
const chats = signal<Readonly<Record<string, ThreadRef>>>({});
const filters = signal<Readonly<Record<string, Filters>>>({});

export const projectTab = (project: ThreadRef): ProjectTab => tabs()[threadKey(project)] ?? "feed";
export const projectPage = (project: ThreadRef): ProjectPage | undefined => pages()[threadKey(project)]?.at(-1);
export const projectDepth = (project: ThreadRef): number => pages()[threadKey(project)]?.length ?? 0;

const setPages = (project: ThreadRef, change: (open: readonly ProjectPage[]) => readonly ProjectPage[]) =>
  pages.update((all) => ({ ...all, [threadKey(project)]: change(all[threadKey(project)] ?? []) }));

export const showProjectPage = (project: ThreadRef, page: ProjectPage) => setPages(project, (open) => [...open, page]);
export const leaveProjectPage = (project: ThreadRef) => setPages(project, (open) => open.slice(0, -1));

export function showProjectTab(project: ThreadRef, tab: ProjectTab) {
  setPages(project, () => []);
  tabs.update((all) => ({ ...all, [threadKey(project)]: tab }));
}

export const projectFilter = <T extends ProjectTab>(project: ThreadRef, tab: T): Filters[T] => (filters()[threadKey(project)] ?? start)[tab];
export const chooseFilter = <T extends ProjectTab>(project: ThreadRef, tab: T, filter: Filters[T]) =>
  filters.update((all) => ({ ...all, [threadKey(project)]: { ...(all[threadKey(project)] ?? start), [tab]: filter } }));

export const projectChat = (owner: string): ThreadRef | undefined => chats()[owner];

export function showProjectChat(project: ThreadRef, chat: ThreadRef | null) {
  const owner = threadKey(project);
  chats.update(({ [owner]: _, ...rest }) => (chat ? { ...rest, [owner]: { envId: chat.envId, threadId: chat.threadId } } : rest));
  if (chat) showProjectTab(project, "chats");
}

const aim = signal<{ owner: string; postId: string } | null>(null);
export const projectAim = (project: ThreadRef): string | undefined => (aim()?.owner === threadKey(project) ? aim()?.postId : undefined);
export const reachedProjectAim = () => aim.set(null);
export function showProjectPost(project: ThreadRef, postId: string) {
  showProjectTab(project, "feed");
  chooseFilter(project, "feed", "all");
  aim.set({ owner: threadKey(project), postId });
}

export type Summons = { from?: string; itemId?: string; at: number };
const summons = signal<(Summons & { owner: string }) | null>(null);
export const summonedAsk = (project: ThreadRef): Summons | null => (summons()?.owner === threadKey(project) ? summons() : null);
export const reachedAsk = () => summons.set(null);
export const showAsk = (project: ThreadRef, which?: Pick<Summons, "from" | "itemId">) => summons.set({ owner: threadKey(project), at: Date.now(), ...which });

const tops = signal<Readonly<Record<string, number>>>({});
export const projectTops = (project: ThreadRef): number => tops()[threadKey(project)] ?? 0;

export function pressProjectTab(project: ThreadRef, tab: ProjectTab) {
  const owner = threadKey(project);
  if (projectTab(project) !== tab || projectPage(project)) return showProjectTab(project, tab);
  if (tab === "chats" && projectChat(owner)) return showProjectChat(project, null);
  tops.update((all) => ({ ...all, [owner]: (all[owner] ?? 0) + 1 }));
}

export const watchedProjectChat = (owner: string | null): ThreadRef | undefined =>
  owner !== null && tabs()[owner] === "chats" && !pages()[owner]?.length ? chats()[owner] : undefined;
