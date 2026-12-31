import { batch, signal } from "nsh";
import type { AgentKind } from "../store/types";

export type SettingsPage =
  | "general"
  | "appearance"
  | "chat"
  | "archive"
  | "shortcuts"
  | "agents"
  | "permissions"
  | "browser"
  | "usage"
  | "projects"
  | "git"
  | "diffs"
  | "worktrees"
  | "machines"
  | "about";

export type SettingsSubpage =
  | { kind: "addAgent"; driver?: AgentKind }
  | { kind: "agent"; id: string; action?: "install" | "signIn" | "new" }
  | { kind: "agentCommand"; id: string }
  | { kind: "browserProfiles" }
  | { kind: "project"; envId: string; projectId: string }
  | { kind: "cleanupRules" }
  | { kind: "worktreeList"; path?: string };

const drawer = signal(false);
const searchDialog = signal(false);
const settingsDialog = signal(false);
export const narrowNav = signal(true);
const settingsSection = signal<SettingsPage>("general");

export const drawerOpen = () => drawer();
export const setDrawerOpen = (open: boolean) => drawer.set(open);
export const searchOpen = () => searchDialog();
export const setSearchOpen = (open: boolean) => searchDialog.set(open);
export const settingsOpen = () => settingsDialog();

const usageFocus = signal<{ section: "limits" | "tokens" } | null>(null);

export const usageSettingsRequest = () => usageFocus();
export const usageSettingsFocus = () => usageFocus()?.section;

export function openUsageSettings(section: "limits" | "tokens") {
  batch(() => {
    openSettings("usage");
    usageFocus.set({ section });
  });
}

const subpage = signal<SettingsSubpage | null>(null);

export const settingsSubpage = () => subpage();
export const setSettingsSubpage = (next: SettingsSubpage | null) => subpage.set(next);

export const setSettingsOpen = (open: boolean) => {
  if (!open) {
    usageFocus.set(null);
    narrowNav.set(true);
  }
  settingsDialog.set(open);
};

export const settingsPage = () => settingsSection();

export function openSettings(page?: SettingsPage, next: SettingsSubpage | null = null) {
  if (page) {
    narrowNav.set(false);
    setSettingsPage(page, next);
  }
  settingsDialog.set(true);
}

export function setSettingsPage(page: SettingsPage, next: SettingsSubpage | null = null) {
  batch(() => {
    usageFocus.set(null);
    subpage.set(next);
    settingsSection.set(page);
  });
}
