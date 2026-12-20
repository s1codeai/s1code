import { computed, signal } from "nsh";
import { focusWorktreeSettings } from "../../shared/dialogs";
import { defaultEnvId, environmentOf, environments, hasPermission, isLive, LOCAL, settingsIn, workspacesIn } from "../../store/session";

const chosen = signal<{ envId: string; projectId: string | null }>({ envId: LOCAL, projectId: null });
const everyMachine = signal(false);

export const settingsTarget = computed(() => environmentOf(chosen().envId) ? chosen().envId : defaultEnvId());
export const settingsProjectId = () => chosen().projectId;
export const settingsProjects = computed(() => workspacesIn(settingsTarget()));
export const settingsProject = computed(() => {
  const id = settingsProjectId();
  return id === null ? undefined : settingsProjects().find(project => project.projectId === id);
});
export const scopedSettings = () => settingsIn(settingsTarget());
export const settingsWritable = () => isLive() && hasPermission(settingsTarget(), "settingsWrite");
export const setSettingsTarget = (envId: string) => chosen.set({ envId, projectId: null });
export const setProjectSettingsTarget = (envId: string, projectId: string | null) => chosen.set({ envId, projectId });

export const targetsEveryMachine = () => everyMachine() && environments().length > 1;
export const setEveryMachineTarget = (every: boolean) => everyMachine.set(every);
export const targetMachines = () => environments().filter((env) => targetsEveryMachine() || env.envId === settingsTarget());

export function openWorktreeSettings(envId = settingsTarget(), path?: string) {
  setSettingsTarget(envId);
  focusWorktreeSettings(path);
}
