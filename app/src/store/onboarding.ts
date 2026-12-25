import { Client } from "s1-native";
import { completeOnboarding, prefs, prefsHydration, startOnboarding } from "../features/settings/prefs";
import { later } from "../lib/timers";
import { allThreads, catalogReady, environments, isOnline, onConnectionChanged, scratchProjects, workspaces, workspacesIn } from "./session";
import type { ActionResult, AgentKind, CallbackMode, TerminalStep, FirstRunView } from "./types";

export { completeOnboarding, startOnboarding };

export function firstRunWorkspace() {
  environments();
  workspaces();
  scratchProjects();
  allThreads();
  return Client.firstRunWorkspace(catalogReady(), prefs().onboarding_started_at !== null);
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

export async function waitForImportedProject(envId: string, projectId: string): Promise<boolean> {
  if (workspacesIn(envId).some((project) => project.projectId === projectId)) return true;
  if (!isOnline(envId)) return false;
  return new Promise((resolve) => {
    function finish(ready: boolean) {
      cancel();
      stopProjects();
      stopConnection();
      resolve(ready);
    }
    const cancel = later(10_000, () => finish(false));
    const stopProjects = Client.onProjects(envId, (projects) => {
      if (projects.some((project) => project.projectId === projectId)) finish(true);
    });
    const stopConnection = onConnectionChanged(envId, () => finish(false));
  });
}

export async function bringProjects(envId: string, paths: string[]): Promise<number> {
  let skipped = 0;
  for (const path of paths) {
    const created = await createWelcomeProject(envId, path);
    if (!created.ok || !created.id) {
      skipped += 1;
      continue;
    }
    const result = await agentSessionImport(envId, created.id, path);
    skipped += result.skippedCount + (result.error ? 1 : 0);
  }
  return skipped;
}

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
