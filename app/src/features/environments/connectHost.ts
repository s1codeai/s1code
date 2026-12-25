import { batch, signal } from "nsh";
import { bridged, task } from "../../lib/reactive";
import { failureText } from "../../shared/failures";
import { connectHosts, linkConnectHost, releaseConnectHost, unlinkConnectHost } from "../../store/connect";
import type { ActionResult, ConnectHostView, ConnectTunnelState, FailureCode } from "../../store/types";
import { machineName } from "../../shared/names";
import { environmentOf, hasPermission, LOCAL } from "../../store/session";
import { restartingDaemon } from "../settings/daemon";
import { signedIn, signIn, takeSignInError } from "./accountState";
import { accountLeft, isLeavingAccount, leaveAccount, refreshAccountMachines } from "./accountMachines";

export const restartingHere = (envId: string) => envId === LOCAL && restartingDaemon();

export function connectHostState(envId: () => string) {
  const current = () => connectHosts()[envId()] ?? null;
  const view = bridged(current, () => restartingHere(envId()) || (hasPermission(envId(), "relayRead") && !current()));
  const failure = signal<{ code: FailureCode | null } | null>(null);
  const apply = (pending: Promise<ConnectHostView>) => {
    failure.set(null);
    return pending.then((next) => {
      if (next.error) {
        failure.set({ code: next.error });
        return false;
      }
      refreshAccountMachines();
      return true;
    }).catch(() => {
      failure.set({ code: null });
      return false;
    });
  };
  return { view, failure, apply };
}

export type ConnectHostState = ReturnType<typeof connectHostState>;

const switchedOff = new Set<ConnectTunnelState | null | undefined>(["unlinked", "unlinkPending"]);

export const isLinked = (view: ConnectHostView | null) => view?.tunnel != null && !switchedOff.has(view.tunnel);

export const isListed = (view: ConnectHostView) => view.tunnel != null && view.tunnel !== "unlinked";

export async function leaveConnect(envId: string, listed: { envId: string; name: string }, drop: () => Promise<ActionResult>): Promise<ActionResult> {
  await releaseConnectHost(envId);
  const dropped = await drop();
  if (dropped.ok) leaveAccount(listed.envId, listed.name);
  return dropped;
}

export function linkSwitch(envId: () => string, host: ConnectHostState) {
  const target = signal<boolean | null>(null);
  const refusal = signal<string | null>(null);
  const listedId = () => host.view()?.envId ?? envId();
  const finishing = () => isLeavingAccount(listedId());
  const linked = () => isLinked(host.view()) && host.view()?.relayChanged !== true && !finishing();
  const turnOff = async () => {
    const listed = listedId();
    const env = environmentOf(envId());
    const off = await unlinkConnectHost(envId());
    if (!off.error && env && signedIn()) leaveAccount(listed, machineName(env));
    return off;
  };
  const signInFirst = async () => {
    refusal.set(null);
    if (signedIn()) return true;
    await signIn();
    if (!signedIn()) refusal.set(takeSignInError());
    return signedIn();
  };
  const toggle = task(async (on: boolean) => {
    target.set(on);
    try {
      if (on) {
        if (!await signInFirst()) return;
        await accountLeft(listedId());
      }
      await host.apply(on ? linkConnectHost(envId()) : turnOff());
    } finally {
      target.set(null);
    }
  });
  const problem = () => {
    if (!signedIn() && refusal()) return refusal();
    const failed = host.failure();
    return failed ? failureText(failed.code) : undefined;
  };
  const forget = () => batch(() => {
    refusal.set(null);
    host.failure.set(null);
  });
  return {
    linked,
    forget,
    off: () => finishing() || switchedOff.has(host.view()?.tunnel),
    toggle,
    signInFirst,
    problem,
    checked: () => target() ?? linked(),
    starting: () => host.view()?.tunnel === "starting",
    disabled: () => host.view()?.canLink !== true,
  };
}
