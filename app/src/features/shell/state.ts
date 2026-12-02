import { signal, Storage } from "nsh";
import { currentThreadId, type ThreadView } from "../../store/client";

export type WorkbenchSurface = "changes" | "files" | "subagents" | "tools" | "context" | "child";
export type WorkbenchTab = WorkbenchSurface;
export type WorkbenchLayout = "conversation" | "split" | "workbench";
export type SettingsPage =
  | "general"
  | "agents"
  | "models"
  | "chat"
  | "workspaces"
  | "archived"
  | "shortcuts"
  | "environment"
  | "about";

const widthKey = "workbench-width";
const MIN_WORKBENCH_WIDTH = 280;
const MAX_WORKBENCH_WIDTH = 720;
const DEFAULT_WORKBENCH_WIDTH = 420;

const drawer = signal(false);
const workbench = signal<WorkbenchTab | null>(null);
const workbenchFile = signal<string | null>(null);
const workbenchTool = signal<string | null>(null);
const pinned = signal<ThreadView | null>(null);
const workbenchWidth = signal(DEFAULT_WORKBENCH_WIDTH);
const workbenchMaximized = signal(false);
const workbenchMemory = signal<Map<string, WorkbenchTab>>(new Map());
const searchDialog = signal(false);
const inboxOpen = signal(false);
const settingsDialog = signal(false);
const settingsSection = signal<SettingsPage>("general");
const expanded = signal<Map<string, Set<string>>>(new Map());
const toggled = signal<{ threadId: string; key: string; serial: number } | null>(null);
const drafts = signal<Map<string, string>>(new Map());
const renameTarget = signal<RenameTarget | null>(null);

export type RenamePlace = "title" | "row" | "settings";
export type RenameTarget = { id: string; place: RenamePlace };

export const workbenchMinWidth = MIN_WORKBENCH_WIDTH;
export const workbenchMaxWidth = MAX_WORKBENCH_WIDTH;

export const drawerOpen = () => drawer();
export const setDrawerOpen = (open: boolean) => drawer.set(open);

export const workbenchTab = () => workbench();
export const selectedFile = () => workbenchFile();
export const selectedTool = () => workbenchTool();
export const workbenchWidthValue = () => workbenchWidth();
export const workbenchIsMaximized = () => workbenchMaximized();
export const workbenchLayout = (): WorkbenchLayout => {
  if (workbench() === null) return "conversation";
  return workbenchMaximized() ? "workbench" : "split";
};

export function openWorkbench(tab: WorkbenchTab, file?: string) {
  workbench.set(tab);
  workbenchMaximized.set(false);
  if (file !== undefined) workbenchFile.set(file);
  rememberWorkbench(tab);
}

export function openToolInWorkbench(itemId: string) {
  workbenchTool.set(itemId);
  workbench.set("tools");
  workbenchMaximized.set(false);
  rememberWorkbench("tools");
}

export const closeToolInWorkbench = () => {
  workbenchTool.set(null);
  if (workbenchTab() === "tools") workbench.set("changes");
};

export const pinnedChild = () => pinned();
export function pinChild(thread: ThreadView) {
  pinned.set(thread);
  workbench.set("child");
  workbenchMaximized.set(false);
  rememberWorkbench("child");
}
export function unpinChild() {
  pinned.set(null);
  if (workbenchTab() === "child") workbench.set("subagents");
}

export const closeWorkbench = () => {
  workbench.set(null);
  workbenchMaximized.set(false);
};

export function chooseWorkbenchTab(tab: WorkbenchTab) {
  workbench.set(tab);
  rememberWorkbench(tab);
}

export function toggleWorkbench() {
  if (workbench()) closeWorkbench();
  else openWorkbench(threadWorkbench());
}

export function threadWorkbench(): WorkbenchTab {
  const threadId = currentThreadId();
  return (threadId ? workbenchMemory().get(threadId) : undefined) ?? "changes";
}

export function setWorkbenchWidth(width: number) {
  const clamped = Math.round(Math.max(MIN_WORKBENCH_WIDTH, Math.min(MAX_WORKBENCH_WIDTH, width)));
  workbenchWidth.set(clamped);
  Storage.setItem(widthKey, String(clamped)).catch(() => {});
}

export function toggleWorkbenchMaximized() {
  workbenchMaximized.update((current) => !current);
}

export function setWorkbenchLayout(layout: WorkbenchLayout) {
  if (layout === "conversation") {
    closeWorkbench();
    return;
  }
  if (workbench() === null) openWorkbench(threadWorkbench());
  workbenchMaximized.set(layout === "workbench");
}

export function cycleWorkbenchLayout() {
  switch (workbenchLayout()) {
    case "conversation":
      setWorkbenchLayout("split");
      return;
    case "split":
      setWorkbenchLayout("workbench");
      return;
    default:
      setWorkbenchLayout("conversation");
  }
}

function rememberWorkbench(tab: WorkbenchTab) {
  const threadId = currentThreadId();
  if (!threadId) return;
  workbenchMemory.update((current) => {
    if (current.get(threadId) === tab) return current;
    return new Map(current).set(threadId, tab);
  });
}

export function restoreWorkbenchForThread(threadId: string | null) {
  const remembered = threadId ? workbenchMemory().get(threadId) : undefined;
  if (remembered) workbench.set(remembered);
  else closeWorkbench();
}

export async function restoreWorkbench() {
  const saved = await Storage.getItem(widthKey).catch(() => null);
  const width = saved === null ? Number.NaN : Number(saved);
  if (Number.isFinite(width)) workbenchWidth.set(Math.max(MIN_WORKBENCH_WIDTH, Math.min(MAX_WORKBENCH_WIDTH, Math.round(width))));
}

export const searchOpen = () => searchDialog();
export const setSearchOpen = (open: boolean) => searchDialog.set(open);
export const inboxIsOpen = () => inboxOpen();
export const setInboxOpen = (open: boolean) => inboxOpen.set(open);
export const toggleInbox = () => inboxOpen.update((open) => !open);
export const settingsOpen = () => settingsDialog();
export const setSettingsOpen = (open: boolean) => settingsDialog.set(open);
export const settingsPage = () => settingsSection();
export function openSettings(page?: SettingsPage) {
  if (page) settingsSection.set(page);
  settingsDialog.set(true);
}
export const setSettingsPage = (page: SettingsPage) => settingsSection.set(page);

export function isExpanded(threadId: string | null, key: string): boolean {
  if (!threadId) return false;
  return expanded().get(threadId)?.has(key) ?? false;
}

export function toggleExpanded(threadId: string | null, key: string) {
  if (!threadId) return;
  toggled.update((last) => ({ threadId, key, serial: (last?.serial ?? 0) + 1 }));
  expanded.update((current) => {
    const next = new Map(current);
    const keys = new Set(next.get(threadId) ?? []);
    if (keys.has(key)) keys.delete(key);
    else keys.add(key);
    next.set(threadId, keys);
    return next;
  });
}

export const lastToggled = () => toggled();

export function draftOf(threadId: string | null): string {
  return threadId ? (drafts().get(threadId) ?? "") : "";
}

export function setDraft(threadId: string | null, text: string) {
  if (!threadId) return;
  drafts.update((current) => new Map(current).set(threadId, text));
}

export function isRenaming(id: string, place: RenamePlace): boolean {
  const target = renameTarget();
  return target !== null && target.id === id && target.place === place;
}

export const startRename = (id: string, place: RenamePlace) => renameTarget.set({ id, place });
export const endRename = () => renameTarget.set(null);
