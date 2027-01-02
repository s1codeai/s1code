import { signal } from "nsh";
import { json, persisted } from "../lib/persisted";
import { isDone, threadKey } from "../store/session";
import type { TaskGroup, ThreadRef, ThreadView } from "../store/types";
import { isNarrow } from "../ui/layout";
import { splitFits } from "./layout";
import { retiredWorkbenches } from "./panes";

export type ProjectTab = "feed" | "files" | "chats";
export type ShelfFilter = "all" | "known" | "made" | "reference";
export type ChatFilter = "open" | "done";
type Filters = { files: ShelfFilter; chats: ChatFilter };

const start: Filters = { files: "all", chats: "open" };

const tabs = signal<Readonly<Record<string, ProjectTab>>>({});
const filters = signal<Readonly<Record<string, Filters>>>({});

type Sides = Readonly<Record<string, boolean>>;
const sides = persisted<Sides>("project-side", {}, json((data) =>
  data && typeof data === "object" && !Array.isArray(data) && Object.values(data).every((open) => typeof open === "boolean") ? { ...data } : undefined));
const over = signal<string | null>(null);

export function adoptRetiredSides() {
  const retired = retiredWorkbenches();
  if (retired.size) sides.update((all) => ({ ...Object.fromEntries(retired), ...all }));
}

export const projectSideOpen = (project: ThreadView) =>
  splitFits() ? sides()[threadKey(project)] ?? !isDone(project) : over() === threadKey(project);

export function setProjectSide(project: ThreadRef, open: boolean) {
  if (splitFits()) sides.update((all) => ({ ...all, [threadKey(project)]: open }));
  else over.set(open ? threadKey(project) : null);
}

export const toggleProjectSide = (project: ThreadView) => setProjectSide(project, !projectSideOpen(project));
export const uncoverProject = () => over.set(null);

export function projectSideOverlay(project: ThreadView): "full" | "edge" | undefined {
  if (splitFits() || !projectSideOpen(project)) return undefined;
  return isNarrow() ? "full" : "edge";
}

export const projectTab = (project: ThreadRef): ProjectTab => tabs()[threadKey(project)] ?? "feed";

export function showProjectTab(project: ThreadRef, tab: ProjectTab) {
  tabs.update((all) => ({ ...all, [threadKey(project)]: tab }));
}

export const projectFilter = <T extends keyof Filters>(project: ThreadRef, tab: T): Filters[T] => (filters()[threadKey(project)] ?? start)[tab];
export const chooseFilter = <T extends keyof Filters>(project: ThreadRef, tab: T, filter: Filters[T]) =>
  filters.update((all) => ({ ...all, [threadKey(project)]: { ...(all[threadKey(project)] ?? start), [tab]: filter } }));

export type TaskSection = TaskGroup | "chats";
const foldedAtFirst: Record<TaskSection, boolean> = { you: false, working: false, queued: false, idea: false, chats: true, done: true };
const folds = signal<Readonly<Record<string, boolean>>>({});
const limits = signal<Readonly<Record<string, number>>>({});
const sectionKey = (project: ThreadRef, section: TaskSection) => `${threadKey(project)}\n${section}`;
export const taskFold = (project: ThreadRef, section: TaskSection, alone = false): boolean => folds()[sectionKey(project, section)] ?? (alone || !foldedAtFirst[section]);
export const foldTasks = (project: ThreadRef, section: TaskSection, open: boolean) => folds.update((all) => ({ ...all, [sectionKey(project, section)]: open }));
export const taskLimit = (project: ThreadRef, section: TaskSection): number => limits()[sectionKey(project, section)] ?? 0;
export const moreTasks = (project: ThreadRef, section: TaskSection, more: number) =>
  limits.update((all) => ({ ...all, [sectionKey(project, section)]: (all[sectionKey(project, section)] ?? 0) + more }));

const aim = signal<{ owner: string; postId: string } | null>(null);
export const projectAim = (project: ThreadRef): string | undefined => (aim()?.owner === threadKey(project) ? aim()?.postId : undefined);
export const reachedProjectAim = () => aim.set(null);
export function showProjectPost(project: ThreadRef, postId: string) {
  showProjectTab(project, "feed");
  aim.set({ owner: threadKey(project), postId });
  setProjectSide(project, true);
}

const following = signal<string | null>(null);
export const followingOpen = (project: ThreadRef): boolean => following() === threadKey(project);
export const openFollowing = (project: ThreadRef, open: boolean) => following.set(open ? threadKey(project) : null);
export function showFollowing(project: ThreadRef) {
  showProjectTab(project, "feed");
  setProjectSide(project, true);
  openFollowing(project, true);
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
  if (projectTab(project) !== tab) return showProjectTab(project, tab);
  tops.update((all) => ({ ...all, [owner]: (all[owner] ?? 0) + 1 }));
}
