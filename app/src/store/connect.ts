import { Client } from "s1-native";
import type { ActionResult, ConnectAccountView, ConnectHostRequestView, ConnectHostRequestsView, ConnectHostView, ConnectListView, ConnectSignInView } from "./types";

export const connectAccount = (): Promise<ConnectAccountView> => Client.connectAccount();
export const beginConnectSignIn = (relay: string, clerk: string, clientId: string): Promise<ConnectSignInView> =>
  Client.beginConnectSignIn(relay, clerk, clientId);
export const finishConnectSignIn = (attemptId: number): Promise<ActionResult> => Client.finishConnectSignIn(attemptId);
export const cancelConnectSignIn = (attemptId: number) => Client.cancelConnectSignIn(attemptId);
export const signOutConnect = (): Promise<ActionResult> => Client.signOutConnect();
export const listConnectEnvironments = (): Promise<ConnectListView> => Client.listConnectEnvironments();
export const connectEnvironment = (envId: string, deviceName: string): Promise<ActionResult> => Client.connectEnvironment(envId, deviceName);
export const unlinkDiscoveredEnvironment = (envId: string): Promise<ActionResult> => Client.unlinkDiscoveredEnvironment(envId);
export const connectHost = (envId: string): Promise<ConnectHostView> => Client.connectHost(envId);
export const waitConnectHost = (envId: string, revision: string): Promise<ConnectHostView> => Client.waitConnectHost(envId, revision);
export const linkConnectHost = (envId: string): Promise<ConnectHostView> => Client.linkConnectHost(envId);
export const unlinkConnectHost = (envId: string): Promise<ConnectHostView> => Client.unlinkConnectHost(envId);
export const setConnectApproval = (envId: string, required: boolean): Promise<ConnectHostView> => Client.setConnectApproval(envId, required);
export const approveConnectDevice = (envId: string, key: string): Promise<ConnectHostView> => Client.approveConnectDevice(envId, key);
export const denyConnectDevice = (envId: string, key: string): Promise<ConnectHostView> => Client.denyConnectDevice(envId, key);
export const revokeConnectDevice = (envId: string, key: string): Promise<ConnectHostView> => Client.revokeConnectDevice(envId, key);

export const listConnectHostRequests = (): Promise<ConnectHostRequestsView> => Client.listConnectHostRequests();
export const approveConnectHostRequest = (request: ConnectHostRequestView): Promise<ActionResult> => Client.approveConnectHostRequest(request);
export const rejectConnectHostRequest = (request: ConnectHostRequestView): Promise<ActionResult> => Client.rejectConnectHostRequest(request);
