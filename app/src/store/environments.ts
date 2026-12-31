import { Client } from "s1-native";
import type { ActionResult, AgentPolicy, ComputerAccess, CreatePairingOptions, HostAccessView, IssuedPairingLink, LinkedThreadView, MoveInput, ThreadRef, PairingPreview, PairingScope, PeerAccess, RouteNetwork, SshPromptView, SshStage } from "./types";

const blankToNull = (value: string | null | undefined) => {
  const trimmed = value?.trim();
  return trimmed ? trimmed : null;
};

export const previewPairing = (addressOrLink: string, code?: string, expectedEnvId?: string): Promise<PairingPreview> =>
  Client.previewPairing(addressOrLink.trim(), blankToNull(code), expectedEnvId ?? null);
export const previewSshPairing = (host: string, user: string, port: string, expectedEnvId?: string): Promise<PairingPreview> =>
  Client.previewSshPairing(host.trim(), user.trim(), port.trim(), expectedEnvId ?? null);
export const cancelSshPreview = () => Client.cancelSshPreview();
export const onSshPrompts = (receive: (prompts: SshPromptView[]) => void) => Client.onSshPrompts(receive);
export const answerSshPrompt = (id: string, answer: string | null, keep: boolean) => Client.answerSshPrompt(id, answer, keep);
export const onSshStage = (receive: (stage: SshStage | null | undefined) => void) => Client.onSshStage(receive);
export const sshHosts = (): Promise<string[]> => Client.sshHosts();
export const openPairingUrl = (raw: string) => Client.openPairingUrl(raw);
export const confirmPairing = (attemptId: string, deviceName: string, access: ComputerAccess = "oneWay"): Promise<ActionResult> =>
  Client.confirmPairing(attemptId, deviceName.trim(), access);
export const inviteComputer = (): Promise<IssuedPairingLink> => Client.inviteComputer();
export const waitForComputer = (id: string): Promise<ActionResult> => Client.waitForComputer(id);
export const setTailnetAccess = (envId: string, enabled: boolean): Promise<ActionResult> => Client.setTailnetAccess(envId, enabled);
export const checkEnvironmentRoutes = (envId: string) => Client.checkEnvironmentRoutes(envId);
export const cancelPairing = (attemptId: string) => Client.cancelPairing(attemptId);
export const retryEnvironment = (envId: string): ActionResult => Client.retryEnvironment(envId);
export const forgetEnvironment = (envId: string): Promise<ActionResult> => Client.forgetEnvironment(envId);
export const renameEnvironment = (envId: string, name: string): Promise<ActionResult> => Client.renameEnvironment(envId, name.trim());
export const setEnvironmentPinned = (envId: string, pinned: boolean): Promise<ActionResult> => Client.setEnvironmentPinned(envId, pinned);
export const setEnvironmentEnabled = (envId: string, enabled: boolean): Promise<ActionResult> => Client.setEnvironmentEnabled(envId, enabled);
export const setEnvironmentSshAlias = (envId: string, alias: string): Promise<ActionResult> => Client.setEnvironmentSshAlias(envId, blankToNull(alias));
export const placeForRoute = (envId: string, network: RouteNetwork, connect: boolean): number => Client.placeForRoute(envId, network, connect);
export const reorderEnvironmentRoutes = (envId: string, routeIds: string[]): Promise<ActionResult> => Client.reorderEnvironmentRoutes(envId, routeIds);
export const removeEnvironmentRoute = (envId: string, routeId: string): Promise<ActionResult> => Client.removeEnvironmentRoute(envId, routeId);
export const stopEnvironmentRoutes = (envId: string, routeIds: string[]): Promise<ActionResult> => Client.stopEnvironmentRoutes(envId, routeIds);
export const requestAccess = (envId: string): ActionResult => Client.requestAccess(envId);
export const introduceDevice = (name: string) => Client.introduceDevice(name);
export const removeDevice = (envId: string, id: string): Promise<ActionResult> => Client.removeDevice(envId, id);
export const setDeviceAccess = (envId: string, id: string, scopes: PairingScope[]): Promise<ActionResult> => Client.setDeviceAccess(envId, id, scopes);
export const setSharing = (envId: string, enabled: boolean): Promise<ActionResult> => Client.setSharing(envId, enabled);
export const setAgentPolicy = (envId: string, policy: AgentPolicy): Promise<ActionResult> => Client.setAgentPolicy(envId, policy);
export const hostAccess = (envId: string): Promise<HostAccessView> => Client.hostAccess(envId);
export const togglePairingScope = Client.togglePairingScope;
export const createPairingLink = (envId: string, options: CreatePairingOptions): Promise<IssuedPairingLink> => Client.createPairingLink(envId, options);
export const revokePairingLink = (envId: string, id: string): Promise<ActionResult> => Client.revokePairingLink(envId, id);
export const revokeAuthorizedClient = (envId: string, id: string, scope: "session" | "device"): Promise<ActionResult> =>
  Client.revokeAuthorizedClient(envId, id, scope === "session");
export const revokeOtherClients = (envId: string): Promise<ActionResult> => Client.revokeOtherClients(envId);
export const setTailscaleServe = (envId: string, enabled: boolean, port?: number): Promise<ActionResult> =>
  Client.setTailscaleServe(envId, enabled, port ?? null);
export const setNetworkAccess = (envId: string, enabled: boolean): Promise<ActionResult> => Client.setNetworkAccess(envId, enabled);
export const localEnvironmentEnabled = (): boolean => Client.localEnvironmentEnabled();
export const setLocalEnvironmentEnabled = (enabled: boolean): Promise<ActionResult> => Client.setLocalEnvironmentEnabled(enabled);
export const closeSshTunnels = (): Promise<void> => Client.closeSshTunnels();
export const stopLocalForQuit = (): Promise<ActionResult> => Client.stopLocalForQuit();

export const machineNames = (source: string) => Client.machineNames(source);
export const peerLinks = (source: string) => Client.peerLinks(source);
export const previewPeer = (source: string, targets: string[], access: PeerAccess, renew: boolean) => Client.previewPeer(source, targets, access, renew);
export const peerLinkUsesLan = (address: string) => Client.peerLinkUsesLan(address);
export const linkPeer = (source: string, target: string, access: PeerAccess, back: boolean, allowLan: boolean, via?: string | null, renew = false) =>
  Client.linkPeer(source, target, access, back, via ?? null, renew, allowLan);
export const linkPeerWithCode = (source: string, url: string, code: string, access: PeerAccess, expected: string | null, renew: boolean, allowLan: boolean) =>
  Client.linkPeerWithCode(source, url, code, access, expected, renew, allowLan);
export const unlinkPeer = (source: string, target: string, grantId: string) => Client.unlinkPeer(source, target, grantId);
export const pairThroughPeer = (source: string, target: string, label: string) => Client.pairThroughPeer(source, target, label);

export const recentMoveOptions = (thread: ThreadRef, card?: string) => Client.recentMoveOptions(thread.envId, thread.threadId, card !== undefined);
export const moveOptions = (thread: ThreadRef, card?: string) => Client.moveOptions(thread.envId, thread.threadId, card ?? null);
export const decideMove = (thread: ThreadRef, input: MoveInput) => Client.decideMove(thread.envId, thread.threadId, input);
export const answerLinkRequest = (envId: string, threadId: string, itemId: string, target: string | null): Promise<ActionResult> =>
  Client.answerLinkRequest(envId, threadId, itemId, target);

export const onLinkedThread = (source: string, target: string, id: string, receive: (page: LinkedThreadView) => void) =>
  Client.onLinkedThread(source, target, id, receive);
export const earlierLinkedThread = (key: string) => Client.earlierLinkedThread(key);
