import { t } from "nsh/i18n";
import { agentsIn, hasPermission, settingsIn } from "../../../store/session";
import { saveBrowserSettings } from "../../../store/browser";
import { saveChatDefaults, saveProjectAutoPull, updateSettingsIn, type ChatDefaultsPatch } from "../../../store/settings";
import { setProjectAgent } from "../../../store/threads";
import type { ActionResult, BranchNamingMode, DefaultPullRequestMergeMethod, PermissionMode, ProjectView } from "../../../store/types";
import type { SelectOption } from "../../../ui/Select";
import { permissionHint, permissionLabel, permissionModes, supportedMode } from "../../composer/permission";
import { settingsWritable } from "../../environments/target";
import { settingText, type SettingEntry } from "../rows";
import { accountName } from "../providers/accounts";

export type OverrideKey =
  | "agent" | "permission"
  | "runIn" | "origin" | "followUp" | "restart" | "branchNaming" | "browser" | "autoPull" | "mergeMethod" | "agentCredits";

export type ProjectOverride = {
  entry: SettingEntry;
  value: (project: ProjectView) => string | null;
  machine: (envId: string) => string;
  machineLabel?: (envId: string) => string;
  options: (project: ProjectView) => SelectOption[];
  writable?: (envId: string) => boolean;
  save: (project: ProjectView, value: string | null) => Promise<ActionResult>;
};

const chat = (project: ProjectView) => settingsIn(project.envId).projectChatDefaults.find(({ projectId }) => projectId === project.projectId);
const repository = (project: ProjectView) => settingsIn(project.envId).projectRepositoryDefaults.find(({ projectId }) => projectId === project.projectId);
const saveChat = (project: ProjectView, patch: ChatDefaultsPatch) => saveChatDefaults(project.envId, patch, project.projectId);

const onOff = (): SelectOption[] => [
  { value: "on", label: t("settings.on") },
  { value: "off", label: t("settings.off") },
];
const flag = (value: boolean | null | undefined) => {
  if (value == null) return null;
  return value ? "on" : "off";
};
const flagged = (value: string | null) => value === null ? null : value === "on";

const permissionWire: Record<PermissionMode, NonNullable<ChatDefaultsPatch["permission_mode"]>> = {
  approvalRequired: "approval-required",
  autoAcceptEdits: "auto-accept-edits",
  auto: "auto",
  fullAccess: "full-access",
};
const permissionOf = (value: string) => permissionModes.find((mode) => mode === value) ?? "approvalRequired";

export const savePermission = (envId: string, mode: PermissionMode) => saveChatDefaults(envId, { permission_mode: permissionWire[mode] });

const mergeLabels: Record<DefaultPullRequestMergeMethod, () => string> = {
  lastSelected: () => t("settings.repository.lastSelected"),
  merge: () => t("pr.mergeCommit"),
  squash: () => t("pr.squash"),
  rebase: () => t("pr.rebase"),
};
const mergeWire: Record<DefaultPullRequestMergeMethod, string> = { lastSelected: "last-selected", merge: "merge", squash: "squash", rebase: "rebase" };
const mergeMethods = Object.keys(mergeLabels) as DefaultPullRequestMergeMethod[];
export const mergeOptions = (): SelectOption<DefaultPullRequestMergeMethod>[] => mergeMethods.map((value) => ({ value, label: mergeLabels[value]() }));
export const saveMergeMethod = (envId: string, method: DefaultPullRequestMergeMethod | null, projectId?: string) =>
  updateSettingsIn(envId, { repository_defaults: { project_id: projectId, default_merge_method: method && mergeWire[method] } });
export const saveAgentCredits = (envId: string, remove: boolean | null, projectId?: string) =>
  updateSettingsIn(envId, { repository_defaults: { project_id: projectId, remove_agent_credits_on_merge: remove } });

const branchLabels: Record<BranchNamingMode, () => string> = {
  static: () => t("settings.branchNamingStatic"),
  semantic: () => t("settings.branchNamingSemantic"),
  custom: () => t("settings.branchNamingCustom"),
};
const branchModes = Object.keys(branchLabels) as BranchNamingMode[];
export const branchNamingOptions = (): SelectOption<BranchNamingMode>[] => branchModes.map((value) => ({ value, label: branchLabels[value]() }));

export const branchNamingOf = (project: ProjectView) =>
  settingsIn(project.envId).projectBranchNamingOverrides.find(({ projectId }) => projectId === project.projectId);

const machineAgent = (envId: string) => {
  const enabled = agentsIn(envId).filter((agent) => agent.enabled);
  return enabled.find((agent) => agent.agentId === settingsIn(envId).defaultAgentId) ?? enabled[0];
};
export const projectAgent = (project: ProjectView) =>
  agentsIn(project.envId).find((agent) => agent.agentId === project.defaultAgentId) ?? machineAgent(project.envId);

export const projectOverrides: Record<OverrideKey, ProjectOverride> = {
  agent: {
    entry: settingText("settings.project.agent"),
    value: (project) => project.defaultAgentId || null,
    machine: () => "",
    machineLabel: (envId) => startsWithLastUsed(envId) ? t("settings.start.lastUsed") : accountName(machineAgent(envId)),
    options: (project) => agentsIn(project.envId).filter((agent) => agent.enabled).map((agent) => ({ value: agent.agentId, label: accountName(agent) })),
    writable: (envId) => hasPermission(envId, "operate"),
    save: (project, value) => setProjectAgent(project, value ?? ""),
  },
  permission: {
    entry: settingText("settings.project.permission"),
    value: (project) => chat(project)?.permissionMode ?? null,
    machine: (envId) => settingsIn(envId).defaultPermission,
    machineLabel: (envId) => permissionLabel(settingsIn(envId).defaultPermission),
    options: (project) => {
      const modes = projectAgent(project)?.capabilities.permissionModes ?? permissionModes;
      const current = chat(project)?.permissionMode;
      const shown = permissionModes.filter((mode) => modes.includes(mode) || mode === current);
      return shown.map((mode) => ({ value: mode, label: permissionLabel(mode), description: permissionHint(mode), disabled: supportedMode(modes, mode) !== mode }));
    },
    save: (project, value) => saveChat(project, { permission_mode: value === null ? null : permissionWire[permissionOf(value)] }),
  },
  runIn: {
    entry: settingText("settings.runIn", { aliases: ["new.worktree.current"], keywords: ["worktree"] }),
    value: (project) => {
      const worktree = chat(project)?.defaultToWorktree;
      if (worktree == null) return null;
      return worktree ? "worktree" : "local";
    },
    machine: (envId) => settingsIn(envId).defaultToWorktree ? "worktree" : "local",
    options: () => [
      { value: "local", label: t("settings.runIn.folder") },
      { value: "worktree", label: t("settings.runIn.worktree") },
    ],
    save: (project, value) => saveChat(project, { mode: value === "worktree" || value === "local" ? value : null }),
  },
  origin: {
    entry: settingText("settings.worktree.fromRemote", { aliases: ["new.worktree.startFromOrigin"] }),
    value: (project) => flag(chat(project)?.startFromOrigin),
    machine: (envId) => settingsIn(envId).newWorktreesStartFromOrigin ? "on" : "off",
    options: onOff,
    save: (project, value) => saveChat(project, { start_from_origin: flagged(value) }),
  },
  followUp: {
    entry: settingText("settings.followUp"),
    value: (project) => chat(project)?.followUp ?? null,
    machine: (envId) => settingsIn(envId).followUp,
    options: () => [
      { value: "queue", label: t("settings.followQueue"), description: t("settings.followQueueHint") },
      { value: "steer", label: t("settings.followSteer"), description: t("settings.followSteerHint") },
    ],
    save: (project, value) => saveChat(project, { follow_up: value === "queue" || value === "steer" ? value : null }),
  },
  restart: {
    entry: settingText("settings.continueAfterRestart"),
    value: (project) => flag(chat(project)?.continueAfterRestart),
    machine: (envId) => settingsIn(envId).continueAfterRestart ? "on" : "off",
    options: onOff,
    save: (project, value) => saveChat(project, { continue_after_restart: flagged(value) }),
  },
  branchNaming: {
    entry: settingText("settings.branchNaming", { aliases: ["settings.branchNamingPrefix", "settings.branchNamingInstructions"] }),
    value: (project) => {
      const own = branchNamingOf(project);
      return own && (own.mode ?? own.prefix ?? own.instructions) != null ? own.mode ?? settingsIn(project.envId).branchNamingMode : null;
    },
    machine: (envId) => settingsIn(envId).branchNamingMode,
    options: branchNamingOptions,
    save: (project, value) => updateSettingsIn(project.envId, { branch_naming: {
      project_id: project.projectId, mode: value, ...(value === null ? { prefix: null, instructions: null } : {}),
    } }),
  },
  browser: {
    entry: settingText("settings.browser.access"),
    value: (project) => flag(settingsIn(project.envId).browser.projectAccess.find((row) => row.projectId === project.projectId)?.enabled),
    machine: (envId) => settingsIn(envId).browser.agentAccess ? "on" : "off",
    options: onOff,
    save: (project, value) => saveBrowserSettings(project.envId, { kind: "project_access", project_id: project.projectId, enabled: flagged(value) }),
  },
  autoPull: {
    entry: settingText("settings.autoPull", { keywords: ["pull", "fast forward"] }),
    value: (project) => flag(settingsIn(project.envId).projectAutoPullOverrides.find(({ projectId }) => projectId === project.projectId)?.enabled),
    machine: (envId) => settingsIn(envId).defaultAutoPull ? "on" : "off",
    options: onOff,
    save: (project, value) => saveProjectAutoPull(project.projectId, flagged(value), project.envId),
  },
  mergeMethod: {
    entry: settingText("settings.repository.mergeMethod", { keywords: ["merge", "pull request"] }),
    value: (project) => repository(project)?.defaultMergeMethod ?? null,
    machine: (envId) => settingsIn(envId).defaultMergeMethod,
    options: mergeOptions,
    save: (project, value) => saveMergeMethod(project.envId, mergeMethods.find((method) => method === value) ?? null, project.projectId),
  },
  agentCredits: {
    entry: settingText("settings.repository.agentCredits", { keywords: ["merge", "commit", "squash"] }),
    value: (project) => flag(repository(project)?.removeAgentCreditsOnMerge),
    machine: (envId) => settingsIn(envId).removeAgentCreditsOnMerge ? "on" : "off",
    options: onOff,
    save: (project, value) => saveAgentCredits(project.envId, flagged(value), project.projectId),
  },
};

export const alwaysShown: OverrideKey[] = ["agent", "permission"];
export const optionalOverrides = (Object.keys(projectOverrides) as OverrideKey[]).filter((key) => !alwaysShown.includes(key));

export const ownSettings = (project: ProjectView) =>
  (Object.keys(projectOverrides) as OverrideKey[]).filter((key) => projectOverrides[key].value(project) !== null);

export const overrideWritable = (key: OverrideKey, envId: string) => (projectOverrides[key].writable ?? settingsWritable)(envId);

export function pinnedStart(envId: string) {
  const settings = settingsIn(envId);
  const agent = agentsIn(envId).find((entry) => entry.agentId === settings.defaultAgentId && entry.enabled);
  const config = settings.agents.find((entry) => entry.agentId === agent?.agentId);
  if (!agent || !config || !agent.models.some((model) => model.modelId === config.defaultModel)) return undefined;
  return { agent, selection: { agentId: agent.agentId, modelId: config.defaultModel, effort: config.defaultEffort, serviceTier: "" } };
}

export const startsWithLastUsed = (envId: string) => pinnedStart(envId) === undefined;
