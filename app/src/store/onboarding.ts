import { Client } from "s1-native";
import { loadStored, writeStored } from "../lib/persisted";
import { allThreads, catalogReady, environments, scratchProjects, workspaces } from "./session";
import type { ActionResult, AgentKind, CallbackMode, TerminalStep, WelcomeImportSelection } from "./types";

export function firstRunWorkspace() {
  environments();
  workspaces();
  scratchProjects();
  allThreads();
  return Client.firstRunWorkspace(catalogReady());
}

export const providerInstallState = (envId: string, instanceId: string, afterRevision?: number) =>
  Client.providerInstallState(envId, instanceId, afterRevision);
export const startProviderInstall = (envId: string, instanceId: string) =>
  Client.startProviderInstall(envId, instanceId);
export const cancelProviderInstall = (envId: string, instanceId: string, operationId: string) =>
  Client.cancelProviderInstall(envId, instanceId, operationId);

export const providerAuthState = (envId: string, instanceId: string, afterRevision?: number) =>
  Client.providerAuthState(envId, instanceId, afterRevision);
export const startProviderAuth = (envId: string, instanceId: string, mode: CallbackMode, methodId?: string) =>
  Client.startProviderAuth(envId, instanceId, mode, methodId);
export const respondProviderAuth = (envId: string, instanceId: string, flowId: string, interactionId: string, field: string, value: string) =>
  Client.respondProviderAuth(envId, instanceId, flowId, interactionId, field, value);
export const completeProviderAuth = (envId: string, instanceId: string, flowId: string, code: string) =>
  Client.completeProviderAuth(envId, instanceId, flowId, code);
export const cancelProviderAuth = (envId: string, instanceId: string, flowId: string) =>
  Client.cancelProviderAuth(envId, instanceId, flowId);
export const providerSetupTerminal = (envId: string, instanceId: string, step: TerminalStep) =>
  Client.providerSetupTerminal(envId, instanceId, step);
export const refreshProviders = (envId: string) => Client.refreshAgents(envId);
export const turnOnProvider = (envId: string, instanceId: string, driver: AgentKind) =>
  Client.updateSettings(envId, JSON.stringify({
    provider_instance_mutation: { operation: "patch", instance_id: instanceId, driver, patch: { enabled: true } },
  }));

export const agentSessionScan = (envId: string) => Client.agentSessionScan(envId);
export async function createWelcomeProject(envId: string, path: string): Promise<ActionResult> {
  const created = await Client.createProject(envId, path);
  if (created.code !== "alreadyExists") return created;
  const scan = await agentSessionScan(envId);
  const id = scan.candidates.find((candidate) => candidate.path === path)?.projectId;
  return id ? { ok: true, id } : created;
}
export const agentSessionImport = (envId: string, projectId: string, expectedWorkspaceRoot: string) =>
  Client.agentSessionImport(envId, projectId, expectedWorkspaceRoot);

const selectionKey = (envId: string) => `welcome-import-selection:${envId}`;
export const saveImportSelection = (envId: string, selection: WelcomeImportSelection | null) =>
  writeStored(selectionKey(envId), JSON.stringify(selection));

export async function readImportSelection(envId: string): Promise<WelcomeImportSelection | null> {
  const raw = await loadStored(selectionKey(envId));
  if (raw === null) return null;
  const value = JSON.parse(raw);
  if (value === null) return null;
  const strings = (list: unknown) => Array.isArray(list) && list.every((key) => typeof key === "string");
  if (!strings(value.keys) || !strings(value.knownKeys) || typeof value.optedOut !== "boolean") {
    throw new Error("Invalid Welcome import selection");
  }
  return { keys: value.keys, knownKeys: value.knownKeys, optedOut: value.optedOut };
}
