import { Client } from "s1-native";
import { completeOnboarding, prefs, prefsHydration } from "../features/settings/prefs";
import { allThreads, catalogReady, environments, scratchProjects, workspaces } from "./session";
import type { ActionResult, AgentKind, CallbackMode, TerminalStep, FirstRunView } from "./types";

export { completeOnboarding };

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
  const created = await Client.createProject(envId, path, null, []);
  if (created.code !== "alreadyExists") return created;
  const scan = await agentSessionScan(envId);
  const id = scan.candidates.find((candidate) => candidate.path === path)?.projectId;
  return id ? { ok: true, id } : created;
}
export const agentSessionImport = (envId: string, projectId: string, expectedWorkspaceRoot: string) =>
  Client.agentSessionImport(envId, projectId, expectedWorkspaceRoot);

export function firstRunDecision(): FirstRunView {
  if (prefsHydration() !== "ready") return { decision: "pending", persistCompletion: false };
  if (prefs().onboarding_completed_at) return { decision: "app", persistCompletion: false };
  return firstRunWorkspace();
}


export async function resolveFirstRun() {
  const gate = firstRunDecision();
  if (gate.persistCompletion) await completeOnboarding();
  return gate.decision;
}

export { readImportSelection, restoreImportPaths, saveImportSelection } from "./welcomeSelection";
