import { computed, signal } from "nsh";
import { Client, type UpdateRunView, type UpdateSelection } from "s1-native";
import { firstBy } from "../lib/collections";

const fleet = signal(Client.updates());
const started = new Set<() => void>();
const finished = new Set<(run: UpdateRunView) => void>();
let seen = 0;
let announced = 0;
Client.onUpdates((view) => {
  fleet.set(view);
  const run = view.run;
  if (run && run.id !== seen) {
    seen = run.id;
    for (const listener of started) listener();
  }
  if (run?.phase !== "finished" || run.id === announced) return;
  announced = run.id;
  for (const listener of finished) listener(run);
});

export function onUpdateRunStarted(listener: () => void): () => void {
  started.add(listener);
  return () => started.delete(listener);
}

export function onUpdateRunFinished(listener: (run: UpdateRunView) => void): () => void {
  finished.add(listener);
  return () => finished.delete(listener);
}

export const updates = () => fleet();
export function updateBusy(): boolean {
  const run = fleet().run;
  return Boolean(run && run.phase !== "finished");
}
const byEnvironment = computed(() => firstBy(fleet().machines, machine => machine.envId));
export const updateMachine = (envId: string) => byEnvironment().get(envId);
export function updatePlan(selection: UpdateSelection, envId?: string, agentId?: string) {
  const current = fleet();
  return selection === "everything" ? current : Client.updatePlan(selection, envId, agentId);
}
export const checkUpdates = Client.checkUpdates;
export const startUpdates = Client.startUpdates;
export const retryUpdates = Client.retryUpdates;
export const dismissUpdates = Client.dismissUpdates;
export const installUpdates = Client.installUpdates;
export const currentUpdates = Client.updates;
export const detachUpdates = Client.detachUpdates;
export const setUpdateChannel = Client.setUpdateChannel;
export { appBuildInfo, displayAppVersion, initAppUpdater, type AppUpgrade } from "./appUpdater";
