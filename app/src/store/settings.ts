import { Client } from "s1-native";
import { environmentOf, LOCAL, settingsIn } from "./session";
import type { ActionResult, AgentKind, AgentSettingsView, FollowUp, ModelSelectionView, RegistryAgentView, ThreadView, WorkRow } from "./types";

export type ModelTier = "main" | "more" | "off";

type AgentModelChange = Partial<Pick<AgentSettingsView,
  "customModels" | "hiddenModels" | "moreModels" | "modelOrder" | "customModelNames" |
  "defaultModel" | "defaultEffort" | "autoCompact"
>> & { modelTiers?: Record<string, ModelTier>; modelFavorite?: { modelId: string; favorite: boolean } };

type ProviderChange = Partial<Pick<AgentSettingsView,
  "displayName" | "enabled" | "env" | "binaryPath" | "homeDir" | "launchArgs" | "shadowHomePath"
>>;

export function agentSettings(agentId: string, envId: string): AgentSettingsView {
  return (
    settingsIn(envId).agents.find((agent) => agent.agentId === agentId) ?? {
      agentId,
      displayName: "",
      shadowHomePath: "",
      registryAgentId: "",
      enabled: true,
      binaryPath: "",
      homeDir: "",
      launchArgs: "",
      env: [],
      customModels: [],
      hiddenModels: [],
      moreModels: [],
      favoriteModels: [],
      modelOrder: [],
      customModelNames: [],
      defaultModel: "",
      defaultEffort: "",
      autoCompact: true,
    }
  );
}

export const rememberModel = (selection: ModelSelectionView, optionsOnly: boolean, envId: string) => Client.rememberModel(envId, selection, optionsOnly);

export const updateSettingsIn = (envId: string, patch: Record<string, unknown>) => Client.updateSettings(envId, JSON.stringify(patch));
export const updateSettings = (patch: Record<string, unknown>) => updateSettingsIn(LOCAL, patch);

export const saveProjectAutoPull = (projectId: string, enabled: boolean | null, envId: string) =>
  updateSettingsIn(envId, { project_auto_pull: { project_id: projectId, enabled } });

export const saveAutoDone = (envId: string, change: { onMerge: boolean } | { afterDays: number | null }) =>
  updateSettingsIn(envId, "onMerge" in change
    ? { sidebar_auto_done_on_merge: change.onMerge }
    : { sidebar_auto_done_after_days: change.afterDays });

export const saveWorkModel = (envId: string, row: WorkRow, model?: ModelSelectionView) =>
  updateSettingsIn(envId, { work_model: { row, model: model && {
    agent_id: model.agentId, model_id: model.modelId, effort: model.effort || undefined, service_tier: model.serviceTier || undefined,
  } } });

export const supportsChatRetention = (envId: string) => environmentOf(envId) !== undefined && Client.supportsChatRetention(envId);
export const saveChatRetention = (envId: string, change: { archiveAfterDays: number | null } | { deleteAfterDays: number | null }) =>
  updateSettingsIn(envId, { chat_retention: "archiveAfterDays" in change
    ? { archive_after_days: change.archiveAfterDays }
    : { delete_after_days: change.deleteAfterDays } });

export function saveAgentSettings(agentId: string, change: AgentModelChange, envId: string): Promise<ActionResult> {
  return updateSettingsIn(envId, {
    agent_model_patch: {
      agent_id: agentId,
      custom_models: change.customModels,
      hidden_models: change.hiddenModels,
      more_models: change.moreModels,
      model_tiers: change.modelTiers,
      model_order: change.modelOrder,
      custom_model_names: change.customModelNames && Object.fromEntries(change.customModelNames.map(({ modelId, name }) => [modelId, name])),
      default_model: change.defaultModel,
      default_effort: change.defaultEffort,
      model_favorite: change.modelFavorite && { model_id: change.modelFavorite.modelId, favorite: change.modelFavorite.favorite },
      auto_compact: change.autoCompact,
    },
  });
}

function providerPatch(fields: ProviderChange) {
  return {
    display_name: fields.displayName,
    enabled: fields.enabled,
    environment: fields.env && Object.fromEntries(fields.env.map(({ key, value }) => [key, value])),
    config: {
      binary_path: fields.binaryPath,
      home_path: fields.homeDir,
      launch_args: fields.launchArgs,
      shadow_home_path: fields.shadowHomePath,
    },
  };
}

function providerCreation(instanceId: string, driver: AgentKind, fields: ProviderChange, registry?: RegistryAgentView) {
  const acp_registry = registry && { agent_id: registry.agentId, version: registry.version, distribution: registry.distribution };
  return { operation: "create", instance_id: instanceId, instance: { driver, ...providerPatch(fields), acp_registry } };
}

export function saveProvider(
  operation: "create" | "patch",
  instanceId: string,
  driver: AgentKind,
  fields: ProviderChange,
  envId: string,
  registry?: RegistryAgentView,
): Promise<ActionResult> {
  return updateSettingsIn(envId, {
    provider_instance_mutation: operation === "create"
      ? providerCreation(instanceId, driver, fields, registry)
      : { operation, instance_id: instanceId, driver, patch: providerPatch(fields) },
  });
}

export const removeProvider = (instanceId: string, envId: string) =>
  updateSettingsIn(envId, { provider_instance_mutation: { operation: "remove", instance_id: instanceId } });
export const refreshProvider = (instanceId: string, envId: string) => Client.refreshProvider(envId, instanceId);
export const providerUsesRegistryAgent = (agentId: string, envId: string) => settingsIn(envId).agents.some((instance) => instance.registryAgentId === agentId);

export const acpRegistry = (envId: string) => Client.acpRegistry(envId);
export const recentAcpRegistry = (envId: string) => Client.recentAcpRegistry(envId);
export const searchAcpRegistry = (agents: RegistryAgentView[], query: string) => Client.searchAcpRegistry(agents, query);
export const acpRegistryPrepare = (agent: RegistryAgentView, install: boolean, envId: string) =>
  Client.acpRegistryPrepareIn(envId, agent.agentId, agent.version, agent.distribution, install);
export const connectDefaults = () => Client.connectDefaults();
export const discoverSourceControl = (envId: string) => Client.discoverSourceControl(envId);
export const startGitHubAppSignIn = (envId: string) => Client.startGithubAppSignIn(envId);
export const waitGitHubAppSignIn = (envId: string) => Client.waitGithubAppSignIn(envId);
export const cancelGitHubAppSignIn = (envId: string, signOut: boolean) => Client.cancelGithubAppSignIn(envId, signOut);
export const githubAppAccess = (envId: string, repository: string) => Client.githubAppAccess(envId, repository);

export type ChatDefaultsPatch = {
  agent_id?: string | null;
  permission_mode?: "approval-required" | "auto-accept-edits" | "auto" | "full-access" | null;
  follow_up?: FollowUp | null;
  continue_after_restart?: boolean | null;
  mode?: "local" | "worktree" | null;
  start_from_origin?: boolean | null;
};

export function projectFollowUp(thread: ThreadView): FollowUp {
  settingsIn(thread.envId);
  return Client.projectFollowUp(thread.envId, thread.projectId);
}

export const saveChatDefaults = (envId: string, change: ChatDefaultsPatch, projectId?: string) =>
  updateSettingsIn(envId, { chat_defaults: { project_id: projectId, ...change } });

export function saveMaintenance(change: { keepAwake?: boolean; healthCheckMinutes?: number; agentUpdateChecks?: boolean }, envId: string): Promise<ActionResult> {
  const current = settingsIn(envId);
  return updateSettingsIn(envId, {
    maintenance: {
      keep_awake: change.keepAwake ?? current.keepAwake,
      health_check_minutes: change.healthCheckMinutes ?? current.healthCheckMinutes,
      agent_update_checks: change.agentUpdateChecks ?? current.agentUpdateChecks,
    },
  });
}

export const saveGitFetchInterval = (envId: string, seconds: number) => Client.updateGitFetchInterval(envId, seconds);

export const saveWorktreesDirectory = (envId: string, directory: string) => updateSettingsIn(envId, { worktrees_directory: directory });

export const refreshAgents = (envId: string) => Client.refreshAgents(envId);
export const checkAgentSetup = (envId: string) => Client.checkAgentSetup(envId);
export const restartDaemon = () => Client.restartDaemon(LOCAL);
export const daemonInfo = (envId = LOCAL) => Client.daemonInfo(envId).then((info) => info ?? null);
