import { Client } from "s1-native";
import type { ActionResult, CreatePairingOptions, HostAccessView, IssuedPairingLink, PairingPreview } from "./types";

const blankToNull = (value: string | null | undefined) => {
  const trimmed = value?.trim();
  return trimmed ? trimmed : null;
};

export const previewPairing = (addressOrLink: string, code?: string, expectedEnvId?: string): Promise<PairingPreview> =>
  Client.previewPairing(addressOrLink.trim(), blankToNull(code), expectedEnvId ?? null);
export const openPairingUrl = (raw: string) => Client.openPairingUrl(raw);
export const confirmPairing = (attemptId: string, deviceName: string): Promise<ActionResult> =>
  Client.confirmPairing(attemptId, deviceName.trim());
export const cancelPairing = (attemptId: string) => Client.cancelPairing(attemptId);
export const retryEnvironment = (envId: string): ActionResult => Client.retryEnvironment(envId);
export const forgetEnvironment = (envId: string): Promise<ActionResult> => Client.forgetEnvironment(envId);
export const renameEnvironment = (envId: string, name: string): Promise<ActionResult> => Client.renameEnvironment(envId, name.trim());
export const setEnvironmentPinned = (envId: string, pinned: boolean): Promise<ActionResult> => Client.setEnvironmentPinned(envId, pinned);
export const setEnvironmentEnabled = (envId: string, enabled: boolean): Promise<ActionResult> => Client.setEnvironmentEnabled(envId, enabled);
export const setEnvironmentSshAlias = (envId: string, alias: string): Promise<ActionResult> => Client.setEnvironmentSshAlias(envId, blankToNull(alias));
export const reorderEnvironmentRoutes = (envId: string, routeIds: string[]): Promise<ActionResult> => Client.reorderEnvironmentRoutes(envId, routeIds);
export const removeEnvironmentRoute = (envId: string, routeId: string): Promise<ActionResult> => Client.removeEnvironmentRoute(envId, routeId);
export const hostAccess = (envId: string): Promise<HostAccessView> => Client.hostAccess(envId);
export const createPairingLink = (envId: string, options: CreatePairingOptions): Promise<IssuedPairingLink> => Client.createPairingLink(envId, options);
export const revokePairingLink = (envId: string, id: string): Promise<ActionResult> => Client.revokePairingLink(envId, id);
export const revokeAuthorizedClient = (envId: string, id: string): Promise<ActionResult> => Client.revokeAuthorizedClient(envId, id);
export const revokeOtherClients = (envId: string): Promise<ActionResult> => Client.revokeOtherClients(envId);
export const setTailscaleServe = (envId: string, enabled: boolean, port?: number): Promise<ActionResult> =>
  Client.setTailscaleServe(envId, enabled, port ?? null);
export const setNetworkAccess = (envId: string, enabled: boolean): Promise<ActionResult> => Client.setNetworkAccess(envId, enabled);
export const localEnvironmentEnabled = (): boolean => Client.localEnvironmentEnabled();
export const setLocalEnvironmentEnabled = (enabled: boolean): Promise<ActionResult> => Client.setLocalEnvironmentEnabled(enabled);
export const stopLocalForQuit = (): Promise<ActionResult> => Client.stopLocalForQuit();
