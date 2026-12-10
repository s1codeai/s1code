import { batch, signal } from "nsh";

export type SettingsPage =
  | "general"
  | "providers"
  | "source-control"
  | "diffs"
  | "chat"
  | "automations"
  | "workspaces"
  | "archived"
  | "usage"
  | "shortcuts"
  | "environment"
  | "sharing"
  | "about";

export type AutomationsFocus = { envId?: string; taskId?: string; threadId?: string };

const drawer = signal(false);
const searchDialog = signal(false);
const settingsDialog = signal(false);
const settingsSection = signal<SettingsPage>("general");

export const drawerOpen = () => drawer();
export const setDrawerOpen = (open: boolean) => drawer.set(open);
export const searchOpen = () => searchDialog();
export const setSearchOpen = (open: boolean) => searchDialog.set(open);
export const settingsOpen = () => settingsDialog();

const usageFocus = signal<{ section: "limits" | "tokens"; envId?: string } | null>(null);
const automationsFocus = signal<AutomationsFocus | null>(null);

export const usageSettingsRequest = () => usageFocus();
export const usageSettingsFocus = () => usageFocus()?.section;
export const automationsSettingsFocus = () => automationsFocus();
export const clearAutomationsFocus = () => automationsFocus.set(null);

export function openUsageSettings(section: "limits" | "tokens", envId?: string) {
  batch(() => {
    openSettings("usage");
    usageFocus.set({ section, envId });
  });
}

export function openAutomationsSettings(focus?: AutomationsFocus) {
  batch(() => {
    openSettings("automations");
    automationsFocus.set(focus ?? null);
  });
}

const worktreeFocus = signal<string | true | null>(null);

export const showWorktreeSettingsFirst = () => worktreeFocus() !== null;

export const focusedWorktree = () => {
  const focused = worktreeFocus();
  return typeof focused === "string" ? focused : null;
};

export const setSettingsOpen = (open: boolean) => {
  if (!open) {
    worktreeFocus.set(null);
    usageFocus.set(null);
    automationsFocus.set(null);
  }
  settingsDialog.set(open);
};

export function focusWorktreeSettings(path?: string) {
  openSettings("workspaces");
  worktreeFocus.set(path ?? true);
}

export const settingsPage = () => settingsSection();

export function openSettings(page?: SettingsPage) {
  usageFocus.set(null);
  automationsFocus.set(null);
  if (page) settingsSection.set(page);
  settingsDialog.set(true);
}

export function setSettingsPage(page: SettingsPage) {
  usageFocus.set(null);
  automationsFocus.set(null);
  settingsSection.set(page);
}
