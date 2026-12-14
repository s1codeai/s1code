import { computed, signal } from "nsh";
import { focusWorktreeSettings } from "../../shared/dialogs";
import { defaultEnvId, environmentOf, isLive, isOnline, LOCAL, settingsIn, workspacesIn } from "../../store/session";

const chosen = signal<{ envId: string; projectId: string | null }>({ envId: LOCAL, projectId: null });

export const settingsTarget = () => (environmentOf(chosen().envId) ? chosen().envId : defaultEnvId());
export const settingsProjectId = () => chosen().projectId;
export const settingsProjects = computed(() => workspacesIn(settingsTarget()));
export const settingsProject = () => settingsProjects().find((project) => project.projectId === settingsProjectId());
export const scopedSettings = () => settingsIn(settingsTarget());
export const settingsOnline = () => isLive() && isOnline(settingsTarget());
export const setSettingsTarget = (envId: string) => chosen.set({ envId, projectId: null });
export const setProjectSettingsTarget = (envId: string, projectId: string | null) => chosen.set({ envId, projectId });

export function openWorktreeSettings(envId = settingsTarget(), path?: string) {
  setSettingsTarget(envId);
  focusWorktreeSettings(path);
}
