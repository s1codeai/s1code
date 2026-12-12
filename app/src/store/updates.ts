import { signal } from "nsh";
import { Client, type UpdateSelection } from "s1-native";

const fleet = signal(Client.updates());
Client.onUpdates((view) => fleet.set(view));

export const updates = () => fleet();
export function updateBusy(): boolean {
  const run = fleet().run;
  return Boolean(run && run.phase !== "finished");
}
export const updateMachine = (envId: string) => fleet().machines.find((machine) => machine.envId === envId);
export function updatePlan(selection: UpdateSelection, envId?: string, agentId?: string) {
  const current = fleet();
  return selection === "everything" ? current : Client.updatePlan(selection, envId, agentId);
}
export const checkUpdates = Client.checkUpdates;
export const startUpdates = Client.startUpdates;
export const retryUpdates = Client.retryUpdates;
export const dismissUpdates = Client.dismissUpdates;
export const laterUpdates = Client.laterUpdates;
export const setUpdateChannel = Client.setUpdateChannel;
export { appUpgrade, appBuildInfo, displayAppVersion, initAppUpdater } from "./appUpdater";
