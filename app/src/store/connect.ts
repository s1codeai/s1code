import { cleanup, computed, openUrl, signal, untracked } from "nsh";
import { watch } from "../lib/reactive";
import { logProblem } from "../lib/problems";
import { wait } from "../lib/timers";
import { environments, hasPermission } from "./session";
import { Client } from "s1-native";
import type { ActionResult, ConnectAccountView, ConnectHostRequestView, ConnectHostRequestsView, ConnectHostView, ConnectListView, ConnectSignInView } from "./types";

export async function openConnectBrowser(url: string): Promise<boolean> {
  return (await Client.openConnectBrowser(url)) || (await openUrl(url)).opened;
}

export const connectAccount = (): Promise<ConnectAccountView> => Client.connectAccount();
export const beginConnectSignIn = async (relay: string, clerk: string, clientId: string): Promise<ConnectSignInView> => {
  const attempt = await Client.beginConnectSignIn(relay, clerk, clientId);
  if (attempt.kind === "browser" && attempt.authorizeUrl && attempt.attemptId != null) {
    try {
      if (!(await openConnectBrowser(attempt.authorizeUrl))) {
        Client.cancelConnectSignIn(attempt.attemptId);
        return { ...attempt, attemptId: null, error: "remoteEndpointUnavailable" };
      }
    } catch (error) {
      Client.cancelConnectSignIn(attempt.attemptId);
      throw error;
    }
  }
  return attempt;
};
export const finishConnectSignIn = (attemptId: number): Promise<ActionResult> => Client.finishConnectSignIn(attemptId);
export const cancelConnectSignIn = (attemptId: number) => Client.cancelConnectSignIn(attemptId);
export const signOutConnect = (): Promise<ActionResult> => Client.signOutConnect();
export const listConnectEnvironments = (): Promise<ConnectListView> => Client.listConnectEnvironments();
export const checkConnectEnvironment = (envId: string): Promise<ActionResult> => Client.checkConnectEnvironment(envId);
export const connectEnvironment = (envId: string, deviceName: string): Promise<ActionResult> => Client.connectEnvironment(envId, deviceName);
export const unlinkDiscoveredEnvironment = (envId: string): Promise<ActionResult> => Client.unlinkDiscoveredEnvironment(envId);
export const connectHost = (envId: string): Promise<ConnectHostView> => Client.connectHost(envId);
export const linkConnectHost = (envId: string): Promise<ConnectHostView> => changedHost(envId, Client.linkConnectHost(envId));
export const unlinkConnectHost = (envId: string): Promise<ConnectHostView> => changedHost(envId, Client.unlinkConnectHost(envId));
export const releaseConnectHost = (envId: string): Promise<void> => Client.releaseConnectHost(envId);
export const leaveConnectRoute = (envId: string): Promise<ActionResult> => Client.leaveConnectRoute(envId);
export const setConnectApproval = (envId: string, required: boolean): Promise<ConnectHostView> => changedHost(envId, Client.setConnectApproval(envId, required));

type DeviceAction = "approve" | "deny" | "revoke";
const changing = signal(new Map<string, DeviceAction>());
const deviceId = (envId: string, key: string) => JSON.stringify([envId, key]);
export const changingConnectDevice = (envId: string, key: string) => changing().get(deviceId(envId, key));

function deviceAction(action: DeviceAction, run: (envId: string, key: string) => Promise<ConnectHostView>) {
  return async (envId: string, key: string) => {
    const id = deviceId(envId, key);
    if (untracked(changing).has(id)) throw new Error("A decision for this device is already pending");
    changing.update((pending) => new Map(pending).set(id, action));
    try {
      return await changedHost(envId, run(envId, key));
    } finally {
      changing.update((pending) => {
        const next = new Map(pending);
        next.delete(id);
        return next;
      });
    }
  };
}

export const approveConnectDevice = deviceAction("approve", Client.approveConnectDevice);
export const denyConnectDevice = deviceAction("deny", Client.denyConnectDevice);
export const revokeConnectDevice = deviceAction("revoke", Client.revokeConnectDevice);

const hosts = signal<Record<string, ConnectHostView>>({});
export const connectHosts = () => hosts();
const observers = new Map<string, (view: ConnectHostView) => void>();
const ROUTE_SWITCH = 500;

async function changedHost(envId: string, reply: Promise<ConnectHostView>) {
  const observe = observers.get(envId);
  const next = await reply;
  if (!next.error && observe === observers.get(envId)) observe?.(next);
  return next;
}

async function followHost(envId: string) {
  const update = (view: ConnectHostView) => hosts.update((before) => ({ ...before, [envId]: view }));
  const following = () => observers.get(envId) === update;
  observers.set(envId, update);
  try {
    let view = await connectHost(envId);
    while (following()) {
      if (view.error === "disconnected") {
        await wait(ROUTE_SWITCH);
        if (following()) view = await connectHost(envId);
        continue;
      }
      update(view);
      if (view.error || !view.revision) return;
      view = await Client.waitConnectHost(envId, view.revision);
    }
  } catch (error) {
    if (following()) logProblem("Could not follow S1 Connect status", envId, error);
  }
}

function forgetHostView(envId: string) {
  observers.delete(envId);
  hosts.update((before) => {
    const { [envId]: _, ...rest } = before;
    return rest;
  });
}

export function retryConnectHost(envId: string) {
  if (!hosts()[envId]?.error || !hasPermission(envId, "relayRead")) return;
  forgetHostView(envId);
  void followHost(envId);
}

export function watchConnectHosts() {
  const online = computed(() => new Set(environments().filter((env) => hasPermission(env.envId, "relayRead")).map((env) => env.envId)));
  watch(online, (ids) => {
    for (const id of observers.keys()) if (!ids.has(id)) forgetHostView(id);
    for (const id of ids) if (!observers.has(id)) void followHost(id);
  });
  cleanup(() => {
    observers.clear();
    hosts.set({});
  });
}

export async function withDeviceApproval(
  envId: string,
  requireApproval: boolean,
  action: (target: string) => Promise<ConnectHostView>,
): Promise<ConnectHostView> {
  if (requireApproval) {
    const saved = await setConnectApproval(envId, true);
    if (saved.error) return saved;
    if (!saved.requireApproval) throw new Error("Device approval was not enabled");
  }
  return action(envId);
}

export const listConnectHostRequests = (): Promise<ConnectHostRequestsView> => Client.listConnectHostRequests();
export const approveConnectHostRequest = (request: ConnectHostRequestView): Promise<ActionResult> => Client.approveConnectHostRequest(request);
export const rejectConnectHostRequest = (request: ConnectHostRequestView): Promise<ActionResult> => Client.rejectConnectHostRequest(request);
