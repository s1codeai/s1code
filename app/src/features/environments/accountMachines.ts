import { computed, signal } from "nsh";
import { t } from "nsh/i18n";
import { logProblem } from "../../lib/problems";
import { shareInFlight, watch } from "../../lib/reactive";
import { failureText } from "../../shared/failures";
import { report } from "../../shared/feedback";
import { listConnectEnvironments, unlinkDiscoveredEnvironment } from "../../store/connect";
import { environmentOf } from "../../store/session";
import type { ActionResult, ConnectListView } from "../../store/types";
import { signedIn } from "./accountState";

const revision = signal(0);
const listed = signal<ConnectListView | null>(null);
const leaving = signal<ReadonlyMap<string, Promise<void>>>(new Map());

const reading = signal(false);

const load = shareInFlight(() => "", async () => {
  reading.set(true);
  try {
    listed.set(await listConnectEnvironments());
  } catch (error) {
    logProblem("Could not list the machines in the account", "", error);
  } finally {
    reading.set(false);
  }
});

export const refreshAccountMachines = () => revision.update((value) => value + 1);

export const accountMachines = computed(() => {
  const view = signedIn() ? listed() : null;
  if (!view) return undefined;
  const staying = view.environments.filter((env) => !leaving().has(env.envId));
  const freed = view.environments.filter((env) => env.managedTunnel && leaving().has(env.envId)).length;
  return { ...view, environments: staying, tunnelsInUse: Math.max(0, view.tunnelsInUse - freed) };
});

export const accountWaiting = () => signedIn() && reading() && !listed();

export const machinesNotAdded = computed(() =>
  (accountMachines()?.environments ?? []).filter((env) => !env.currentHost && !environmentOf(env.envId)));

export function useAccountMachines(shown: () => boolean = () => true) {
  watch(() => (shown() && signedIn() ? revision() : null), (current) => { if (current !== null) void load(); });
  watch(signedIn, (inside) => { if (!inside) listed.set(null); });
}

export const isLeavingAccount = (envId: string) => leaving().has(envId);

export const accountLeft = (envId: string) => leaving().get(envId) ?? Promise.resolve();

export function leaveAccount(envId: string, name: string) {
  const left = leave(envId, name).finally(() => leaving.update((held) => {
    const next = new Map(held);
    next.delete(envId);
    return next;
  }));
  leaving.update((held) => new Map(held).set(envId, left));
}

async function leave(envId: string, name: string) {
  let left: ActionResult = { ok: false };
  try {
    left = await unlinkDiscoveredEnvironment(envId);
  } catch (error) {
    logProblem("Could not remove a machine from the account", envId, error);
  }
  report(left, (code) => t("remote.forget.relayFailed", { name, reason: failureText(code) }), null);
  if (left.ok) await load();
  else refreshAccountMachines();
}
