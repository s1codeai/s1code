import { computed, signal } from "nsh";
import { openSettings } from "../../shared/dialogs";
import { defaultEnvId, environmentOf, environments, hasPermission, isLive, LOCAL, settingsIn } from "../../store/session";

const chosen = signal(LOCAL);
const everyMachine = signal(false);

export const settingsTarget = computed(() => environmentOf(chosen()) ? chosen() : defaultEnvId());
export const scopedSettings = () => settingsIn(settingsTarget());
export const settingsWritable = (envId = settingsTarget()) => isLive() && hasPermission(envId, "settingsWrite");
export function setSettingsTarget(envId: string) {
  everyMachine.set(false);
  chosen.set(envId);
}

export const targetsEveryMachine = () => everyMachine() && environments().length > 1;
export const setEveryMachineTarget = (every: boolean) => everyMachine.set(every);
export const targetMachines = () => environments().filter((env) => targetsEveryMachine() || env.envId === settingsTarget());

export function openWorktreeSettings(envId = settingsTarget(), path?: string) {
  setSettingsTarget(envId);
  openSettings("worktrees", { kind: "worktreeList", path });
}
