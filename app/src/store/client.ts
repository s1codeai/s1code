import { connectWeb } from "./web";
import { batch, signal, untracked, type Signal } from "nsh";
import {
  Client,
  type ActionResult,
  type AgentKind,
  type AgentSettingsView,
  type AgentView,
  type ModelSelectionView,
  type AnswerView,
  type ApprovalView,
  type Connection,
  type DaemonInfoView,
  type Decision,
  type EnvironmentView,
  type FailureCode,
  type FileTextView,
  type FollowUp,
  type ItemUpdate,
  type ItemView,
  type PermissionMode,
  type ProjectView,
  type RegistryAgentView,
  type SettingsView,
  type WorkspaceRequest,
  type WorktreeOptionsView,
  type ThreadView,
  type TurnView,
} from "s1-native";

export type { RegistryAgentView, RegistryCatalogView, RegistryFailure } from "s1-native";

export type {
  ActionCode,
  ActionResult,
  AgentKind,
  AgentSettingsView,
  AnswerView,
  AgentStatus,
  AgentView,
  ApprovalView,
  Connection,
  ContextResetReason,
  CreationSource,
  DaemonInfoView,
  Decision,
  DelegationStatus,
  EnvironmentKind,
  EnvironmentView,
  FailureCode,
  FileTextView,
  FollowUp,
  HunkView,
  ImageView,
  ItemKind,
  ItemView,
  LimitWindowKind,
  LimitWindowView,
  LimitsView,
  ModelView,
  ModelSelectionView,
  OfflineReason,
  PermissionMode,
  PlanEntryView,
  ProjectKind,
  ProjectView,
  SelectionContextView,
  SettingsView,
  SystemCode,
  ThreadStatus,
  ThreadView,
  Transport,
  TurnView,
  UsageBucketView,
  UsageDayView,
  UsageSummaryView,
  WorkspaceRequest,
  WorktreeOptionsView,
} from "s1-native";

export type Source = "pending" | "live";

export const LOCAL = "local";
type Selection = { envId: string; threadId: string };
type ItemEntry = { value: Signal<ItemView | undefined>; stop: () => void };

const environmentsSignal = signal<EnvironmentView[]>(Client.environments());
const projectsSignal = signal<ProjectView[]>(Client.projects(LOCAL));
const threadsSignal = signal<ThreadView[]>(Client.threads(LOCAL));
const agentsSignal = signal<AgentView[]>(Client.agents(LOCAL));
const settingsSignal = signal<SettingsView>(Client.settings(LOCAL));
const sourceSignal = signal<Source>("pending");
const composingNew = signal(false);
const loadingOlder = signal(false);
const preferredProjectSignal = signal<string | null>(null);
const seenApprovals = new Set<string>();
const approvalListeners = new Set<(added: ApprovalView[], removed: string[]) => void>();
const threadListeners = new Set<(previous: ThreadView[], next: ThreadView[]) => void>();
const approvalsSignal = signal<ApprovalView[]>(Client.approvals());
const selection = signal<Selection | null>(null);
const itemRevision = signal(0);
const itemIdsSignal = signal<string[]>([]);
const turnsSignal = signal<TurnView[]>([]);
const items = new Map<string, ItemEntry>();
let threadStops: (() => void)[] = [];

const connectionListeners = new Set<(connection: Connection) => void>();

Client.onEnvironments((next) => {
  const before = environmentsSignal().find((env) => env.envId === LOCAL)?.connection;
  environmentsSignal.set(next);
  const after = next.find((env) => env.envId === LOCAL)?.connection;
  if (after === undefined || after === before) return;
  for (const listener of connectionListeners) listener(after);
});

export function onLocalConnectionChanged(listener: (connection: Connection) => void): () => void {
  connectionListeners.add(listener);
  return () => connectionListeners.delete(listener);
}
Client.onProjects(LOCAL, (next) => projectsSignal.set(next));
Client.onThreads(LOCAL, (next) => {
  const previous = threadsSignal();
  threadsSignal.set(next);
  selectDefault();
  if (sourceSignal() !== "live") return;
  for (const listener of threadListeners) listener(previous, next);
});

export function onThreadsChanged(listener: (previous: ThreadView[], next: ThreadView[]) => void): () => void {
  threadListeners.add(listener);
  return () => threadListeners.delete(listener);
}
Client.onAgents(LOCAL, (next) => agentsSignal.set(next));
Client.onSettings(LOCAL, (next) => settingsSignal.set(next));
Client.onApprovals((next) => {
  approvalsSignal.set(next);
  const current = new Set(next.map((approval) => approval.requestId));
  const added = next.filter((approval) => !seenApprovals.has(approval.requestId));
  const removed = [...seenApprovals].filter((id) => !current.has(id));
  seenApprovals.clear();
  for (const id of current) seenApprovals.add(id);
  if (sourceSignal() !== "live" || (added.length === 0 && removed.length === 0)) return;
  for (const listener of approvalListeners) listener(added, removed);
});

export function onApprovalsChanged(listener: (added: ApprovalView[], removed: string[]) => void): () => void {
  approvalListeners.add(listener);
  return () => approvalListeners.delete(listener);
}

function applyUpdate(value: Signal<ItemView | undefined>, update: ItemUpdate) {
  switch (update.kind) {
    case "append":
      value.update((current) => (current ? { ...current, text: current.text + update.text } : current));
      return;
    case "full": {
      const snapshot = update.item;
      if (snapshot) {
        batch(() => {
          value.set(snapshot);
          itemRevision.update((revision) => revision + 1);
        });
      }
    }
  }
}

function syncItems(envId: string, ids: string[]) {
  const keep = new Set(ids);
  for (const [id, entry] of items) {
    if (!keep.has(id)) {
      entry.stop();
      items.delete(id);
    }
  }
  batch(() => {
    for (const id of ids) {
      if (items.has(id)) continue;
      const value = signal<ItemView | undefined>(Client.item(envId, id) ?? undefined);
      const stop = Client.onItem(envId, id, (update) => applyUpdate(value, update));
      items.set(id, { value, stop });
    }
    itemIdsSignal.set(ids);
  });
}

function releaseThread() {
  for (const stop of threadStops) stop();
  threadStops = [];
  for (const entry of items.values()) entry.stop();
  items.clear();
}

export function openThread(threadId: string, envId: string = LOCAL) {
  composingNew.set(false);
  const current = selection();
  if (current && current.envId === envId && current.threadId === threadId) return;
  releaseThread();
  selection.set({ envId, threadId });
  syncItems(envId, Client.threadItems(envId, threadId));
  turnsSignal.set(Client.turns(envId, threadId));
  threadStops = [
    Client.onThreadItems(envId, threadId, (ids) => syncItems(envId, ids)),
    Client.onTurns(envId, threadId, (next) => turnsSignal.set(next)),
  ];
  void Client.refreshGitStatus(envId, threadId);
}

const workspaceSeed = signal<{ projectId: string; request: WorkspaceRequest } | null>(null);

export const draftWorkspaceSeed = () => workspaceSeed();
export const clearDraftWorkspaceSeed = () => workspaceSeed.set(null);
export const projectWorktreeOptions = (project: ProjectView): Promise<WorktreeOptionsView | null | undefined> =>
  Client.projectWorktreeOptions(project.envId, project.projectId);

export function startNewThreadOnBranch(thread: ThreadView) {
  batch(() => {
    startNewThread(thread.projectId);
    workspaceSeed.set({
      projectId: thread.projectId,
      request: {
        mode: thread.worktreePath ? "existingWorktree" : "root",
        path: thread.worktreePath,
        branch: thread.gitStatus?.branch ?? thread.branch,
        startFromOrigin: false,
      },
    });
  });
}

const draftAgent = signal<string | null>(null);
const draftRevision = signal(0);
const carriedModel = signal<ModelSelectionView | undefined>(undefined);

export function threadModel(thread: ThreadView): ModelSelectionView {
  return { agentId: thread.agentId, modelId: thread.modelId ?? "", effort: thread.effort ?? "", serviceTier: thread.serviceTier ?? "" };
}

export function pickerSelection(agentId: string, modelId?: string, current?: ModelSelectionView): ModelSelectionView {
  agentsSignal();
  settingsSignal();
  return Client.pickerSelection(agentId, modelId, current);
}

export function newThreadSelection(projectAgent?: string): ModelSelectionView | undefined {
  agentsSignal();
  settingsSignal();
  return Client.newThreadSelection(projectAgent, draftAgent() ?? undefined, carriedModel()) ?? undefined;
}

export const rememberModel = (selection: ModelSelectionView, optionsOnly: boolean) => Client.rememberModel(LOCAL, selection, optionsOnly);
export const draftAgentId = () => draftAgent();
export const newDraftRevision = () => draftRevision();
export const clearDraftAgent = () => draftAgent.set(null);

export function startNewThread(projectId?: string, providerId?: string) {
  const thread = currentThread();
  carriedModel.set(thread ? threadModel(thread) : undefined);
  draftAgent.set(providerId ?? null);
  draftRevision.update((revision) => revision + 1);
  workspaceSeed.set(null);
  if (projectId) preferredProjectSignal.set(projectId);
  releaseThread();
  selection.set(null);
  itemIdsSignal.set([]);
  turnsSignal.set([]);
  composingNew.set(true);
}

function selectDefault() {
  if (selection() || composingNew()) return;
  const roots = threadsSignal().filter((thread) => !thread.parentThreadId && !thread.archived);
  const first = roots[0];
  if (first) openThread(first.threadId, first.envId);
}

export const environmentOf = (envId: string) => environmentsSignal().find((env) => env.envId === envId);
export const localEnvironment = () => environmentsSignal().find((env) => env.envId === LOCAL);
export const projects = () => projectsSignal();
export const NO_WORKSPACE = "scratch";
export const isScratch = (project: ProjectView | undefined) => project?.kind === "scratch";
export const workspaces = () => projectsSignal().filter((project) => !isScratch(project));
export const scratchProject = () => projectsSignal().find((project) => isScratch(project));
export const agents = () => agentsSignal();
export const settings = () => settingsSignal();
export const appVersion = () => Client.appVersion();
export const preferredProject = () => preferredProjectSignal();
export const setPreferredProject = (projectId: string | null) => preferredProjectSignal.set(projectId);
export const source = () => sourceSignal();
export const threads = () => threadsSignal().filter((thread) => !thread.archived);
export const allThreads = () => threadsSignal();
export const archivedThreads = () => threadsSignal().filter((thread) => thread.archived);
export const approvals = () => approvalsSignal();
export const currentItemIds = () => itemIdsSignal();
export const currentTurns = () => turnsSignal();
export const currentThreadId = () => selection()?.threadId ?? null;
export const currentEnvId = () => selection()?.envId ?? null;
export const isComposingNew = () => composingNew();

export const item = (id: string) => items.get(id)?.value();

export function itemForRowLayout(id: string) {
  itemRevision();
  return untracked(() => item(id));
}

export function currentThread(): ThreadView | undefined {
  const selected = selection();
  if (!selected) return undefined;
  return threadsSignal().find((thread) => thread.threadId === selected.threadId && thread.envId === selected.envId);
}

export function agentSettings(agentId: string): AgentSettingsView {
  return (
    settingsSignal().agents.find((agent) => agent.agentId === agentId) ?? {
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

export function updateSettings(patch: Record<string, unknown>): Promise<ActionResult> {
  return Client.updateSettings(LOCAL, JSON.stringify(patch));
}

export type ModelTier = "main" | "more" | "off";

type AgentModelChange = Partial<Pick<AgentSettingsView,
  "customModels" | "hiddenModels" | "moreModels" | "modelOrder" | "customModelNames" |
  "defaultModel" | "defaultEffort" | "autoCompact"
>> & { modelTiers?: Record<string, ModelTier>; modelFavorite?: { modelId: string; favorite: boolean } };

export function saveAgentSettings(agentId: string, change: AgentModelChange): Promise<ActionResult> {
  return updateSettings({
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

type ProviderChange = Partial<Pick<AgentSettingsView,
  "displayName" | "enabled" | "env" | "binaryPath" | "homeDir" | "launchArgs" | "shadowHomePath"
>>;

export function saveProvider(
  operation: "create" | "patch",
  instanceId: string,
  driver: AgentKind,
  fields: ProviderChange,
  registry?: RegistryAgentView,
): Promise<ActionResult> {
  const patch = {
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
  return updateSettings({
    provider_instance_mutation: operation === "create"
      ? { operation, instance_id: instanceId, instance: {
          driver,
          ...patch,
          acp_registry: registry && {
            agent_id: registry.agentId,
            version: registry.version,
            distribution: registry.distribution,
          },
        } }
      : { operation, instance_id: instanceId, driver, patch },
  });
}

export const acpRegistrySearch = (query: string) => Client.acpRegistrySearch(query);
export const acpRegistryPrepare = (agent: RegistryAgentView, install: boolean) =>
  Client.acpRegistryPrepare(agent.agentId, agent.version, agent.distribution, install);
export const providerUsesRegistryAgent = (agentId: string) =>
  settingsSignal().agents.some((instance) => instance.registryAgentId === agentId);

export function removeProvider(instanceId: string): Promise<ActionResult> {
  return updateSettings({ provider_instance_mutation: { operation: "remove", instance_id: instanceId } });
}

export const refreshProvider = (instanceId: string) => Client.refreshProvider(LOCAL, instanceId);

export type ChatDefaultsChange = { agentId?: string; permission?: PermissionMode; followUp?: FollowUp };

export function saveChatDefaults(change: ChatDefaultsChange): Promise<ActionResult> {
  const current = settingsSignal();
  return Client.updateChatDefaults(
    LOCAL,
    change.agentId ?? current.defaultAgentId,
    change.permission ?? current.defaultPermission,
    change.followUp ?? current.followUp,
  );
}

export function saveMaintenance(change: { keepAwake?: boolean; healthCheckMinutes?: number }): Promise<ActionResult> {
  const current = settingsSignal();
  return updateSettings({
    maintenance: {
      keep_awake: change.keepAwake ?? current.keepAwake,
      health_check_minutes: change.healthCheckMinutes ?? current.healthCheckMinutes,
    },
  });
}

export function saveWorktreeLaunch(change: { mode?: "local" | "worktree"; startFromOrigin?: boolean }): Promise<ActionResult> {
  const current = settingsSignal();
  return updateSettings({
    worktree_launch: {
      mode: change.mode ?? (current.defaultToWorktree ? "worktree" : "local"),
      start_from_origin: change.startFromOrigin ?? current.newWorktreesStartFromOrigin,
    },
  });
}

export const saveWorktreesDirectory = (directory: string) => updateSettings({ worktrees_directory: directory });

export function refreshCurrentGitStatus() {
  const thread = currentThread();
  if (thread) void Client.refreshGitStatus(thread.envId, thread.threadId);
}

export const refreshAgents = () => Client.refreshAgents(LOCAL);
export const daemonInfo = (): Promise<DaemonInfoView | null> => Client.daemonInfo(LOCAL).then((info) => info ?? null);
export const restartDaemon = () => Client.restartDaemon(LOCAL);
export const revealPath = (path: string) => Client.revealPath(path);
export const renameProject = (project: ProjectView, name: string) => Client.renameProject(project.envId, project.projectId, name);
export const setProjectAgent = (project: ProjectView, agentId: string) =>
  Client.setProjectAgent(project.envId, project.projectId, agentId);
export const removeProject = (project: ProjectView) => Client.removeProject(project.envId, project.projectId);
export const restoreThread = (thread: ThreadView) => Client.setArchived(thread.envId, thread.threadId, false);
export const setPinned = (thread: ThreadView, pinned: boolean) => Client.setPinned(thread.envId, thread.threadId, pinned);
export const renameThread = (thread: ThreadView, title: string) => Client.renameThread(thread.envId, thread.threadId, title);

export async function deleteThread(thread: ThreadView): Promise<ActionResult> {
  const result = await Client.deleteThread(thread.envId, thread.threadId);
  const selected = selection();
  if (result.ok && selected && selected.threadId === thread.threadId) startNewThread();
  return result;
}

export function switchAgent(thread: ThreadView, agent: AgentView, mode: PermissionMode, choice: ModelSelectionView) {
  return Client.switchAgent(thread.envId, thread.threadId, mode,
    agent.capabilities.plan ? thread.interactionMode : "default", choice);
}

export async function updateModelFor(envId: string, threadId: string, choice: ModelSelectionView): Promise<ActionResult> {
  return Client.updateThreadModel(envId, threadId, choice);
}

export async function updateModel(choice: ModelSelectionView): Promise<ActionResult> {
  const selected = selection();
  if (!selected) return failed("unknownThread");
  return updateModelFor(selected.envId, selected.threadId, choice);
}

export function projectOf(thread: ThreadView | undefined): ProjectView | undefined {
  if (!thread) return undefined;
  return projectsSignal().find((project) => project.projectId === thread.projectId && project.envId === thread.envId);
}

export function rootOf(thread: ThreadView | undefined): string | undefined {
  return thread?.worktreePath ?? projectOf(thread)?.workspaceRoot;
}

export function isScratchThread(thread: ThreadView | undefined): boolean {
  return isScratch(projectOf(thread));
}

export function threadsOf(project: ProjectView): ThreadView[] {
  return threads().filter((thread) => thread.projectId === project.projectId && thread.envId === project.envId);
}

export function allThreadsOf(project: ProjectView): ThreadView[] {
  return threadsSignal().filter((thread) => thread.projectId === project.projectId && thread.envId === project.envId);
}

export function descendantsOf(threadId: string, envId?: string): ThreadView[] {
  const all = threadsSignal();
  const found: ThreadView[] = [];
  const queue = [threadId];
  const seen = new Set(queue);
  while (queue.length > 0) {
    const parent = queue.shift();
    for (const thread of all) {
      if (thread.parentThreadId !== parent || seen.has(thread.threadId)) continue;
      if (envId !== undefined && thread.envId !== envId) continue;
      seen.add(thread.threadId);
      found.push(thread);
      queue.push(thread.threadId);
    }
  }
  return found;
}

export function approvalsFor(threadId: string | null): ApprovalView[] {
  if (!threadId) return [];
  const own = threadsSignal().find((thread) => thread.threadId === threadId);
  const family = new Set([threadId, ...descendantsOf(threadId, own?.envId).map((thread) => thread.threadId)]);
  return approvalsSignal().filter((approval) => family.has(approval.threadId) && (own === undefined || approval.envId === own.envId));
}

export async function boot() {
  sourceSignal.set("live");
  if (Client.canConnect()) await Client.connectLocal();
  else connectWeb();
  selectDefault();
}

function failed(code: FailureCode): ActionResult {
  return { ok: false, code };
}

export function resolveApproval(approval: ApprovalView, decision: Decision): Promise<ActionResult> {
  return Client.resolvePermission(approval.envId, approval.requestId, decision);
}

export async function answerQuestionFor(envId: string, threadId: string, requestId: string, answers: AnswerView[]): Promise<ActionResult> {
  return Client.answerQuestion(envId, threadId, requestId, answers);
}

export async function answerQuestion(requestId: string, answers: AnswerView[]): Promise<ActionResult> {
  const selected = selection();
  if (!selected) return failed("unknownThread");
  return answerQuestionFor(selected.envId, selected.threadId, requestId, answers);
}

export const composerDrafts = {
  restore: (json: string) => Client.draftsRestore(json),
  snapshot: () => Client.draftsSnapshot(),
  text: (threadId: string) => Client.draftText(threadId),
  setText: (threadId: string, text: string) => Client.draftSetText(threadId, text),
  addContext: (threadId: string, record: object) => Client.draftAddContext(threadId, JSON.stringify(record)),
  referenceOffsets: (threadId: string, text: string) => Client.draftReferenceOffsets(threadId, text),
  context: (threadId: string, text: string) => Client.draftContext(threadId, text),
};

export async function sendMessageTo(
  envId: string, threadId: string, text: string, freshContext = false, context = composerDrafts.context(threadId, text),
): Promise<ActionResult> {
  return Client.sendMessage(envId, threadId, text, freshContext, context);
}

export async function sendMessage(text: string, freshContext = false): Promise<ActionResult> {
  const selected = selection();
  if (!selected) return failed("unknownThread");
  return sendMessageTo(selected.envId, selected.threadId, text, freshContext);
}

export async function cancelRunFor(envId: string, threadId: string): Promise<ActionResult> {
  return Client.cancelRun(envId, threadId);
}

export async function cancelRun(): Promise<ActionResult> {
  const selected = selection();
  if (!selected) return failed("unknownThread");
  return cancelRunFor(selected.envId, selected.threadId);
}

export async function setThreadPlan(thread: ThreadView, plan: boolean): Promise<ActionResult> {
  return Client.setInteractionMode(thread.envId, thread.threadId, plan ? "plan" : "default");
}

export async function implementPlanFor(thread: ThreadView, text: string): Promise<ActionResult> {
  if (thread.interactionMode === "plan") {
    const result = await Client.setInteractionMode(thread.envId, thread.threadId, "default");
    if (!result.ok) return result;
  }
  return Client.sendMessage(thread.envId, thread.threadId, text, false);
}

export async function implementPlan(text: string): Promise<ActionResult> {
  const thread = currentThread();
  if (!thread) return failed("unknownThread");
  return implementPlanFor(thread, text);
}

export async function updatePermissionFor(envId: string, threadId: string, mode: PermissionMode): Promise<ActionResult> {
  return Client.updateThread(envId, threadId, mode);
}

export async function updatePermission(mode: PermissionMode): Promise<ActionResult> {
  const selected = selection();
  if (!selected) return failed("unknownThread");
  return updatePermissionFor(selected.envId, selected.threadId, mode);
}

export async function archiveThread(thread?: ThreadView): Promise<ActionResult> {
  const selected = selection();
  const target = thread ? { envId: thread.envId, threadId: thread.threadId } : selected;
  if (!target) return failed("unknownThread");
  const result = await Client.setArchived(target.envId, target.threadId, true);
  if (result.ok && selected && selected.threadId === target.threadId && selected.envId === target.envId) startNewThread();
  return result;
}

export async function addProjectAt(path: string): Promise<ActionResult> {
  const result = await Client.createProject(LOCAL, path);
  if (result.ok && result.id) preferredProjectSignal.set(result.id);
  return result;
}

export async function addProject(title: string): Promise<ActionResult | null> {
  const path = await Client.pickFolder(title);
  return path ? addProjectAt(path) : null;
}

export async function ensureScratchProject(): Promise<ActionResult> {
  const result = await Client.ensureScratchProject(LOCAL);
  if (result.ok && result.id && untracked(() => preferredProjectSignal()) === NO_WORKSPACE) preferredProjectSignal.set(result.id);
  return result;
}

export const plainContextText = (text: string) => Client.plainContextText(text);

function readableTokens(text: string): string {
  return plainContextText(text)
    .replace(/\[([^[\]\n]{0,512})\]\(\.\/[^)\s]+\)/g, "$1")
    .replace(/model:([^\s/]+)\/(\S+)/g, (token: string, agentId: string, modelId: string) => {
      const name = agentsSignal().find((agent) => agent.agentId === agentId)?.models.find((model) => model.modelId === modelId)?.name;
      return name ? name.replace(/ \((?:none|minimal|low|medium|high|xhigh|max|ultra)\)$/i, "") : token;
    })
    .replace(/\s+/g, " ");
}

function titleFrom(text: string): string {
  const line = readableTokens(text.trim().split("\n")[0] ?? "").trim();
  return line.length > 60 ? `${line.slice(0, 57)}...` : line;
}

export type ThreadChoice = { projectId: string; agentId: string; mode: PermissionMode; model: string; effort: string; serviceTier: string; plan: boolean; workspace?: WorkspaceRequest };

export async function createThreadFromDraft(choice: ThreadChoice, text: string): Promise<ActionResult> {
  if (!text.trim()) return failed("emptyMessage");
  const { projectId, agentId, mode, model, effort, serviceTier, plan, workspace } = choice;
  const created = await Client.createThreadWithOptions(LOCAL, projectId, agentId, { permissionMode: mode, interactionMode: plan ? "plan" : "default", model, effort, serviceTier, title: titleFrom(text), initialMessage: text, workspace });
  if (created.ok && created.id) preferredProjectSignal.set(projectId);
  return created;
}

export async function sendInitialMessage(threadId: string, text: string): Promise<ActionResult> {
  const sent = await Client.sendInitialMessage(LOCAL, threadId, text);
  if (sent.ok) openThread(threadId, LOCAL);
  return sent;
}

const subagentSelection = signal<Selection | null>(null);
const subagentRev = signal(0);
const subagentIdsSignal = signal<string[]>([]);
const subagentTurnsSignal = signal<TurnView[]>([]);
const subagentItems = new Map<string, ItemEntry>();
let subagentStops: (() => void)[] = [];

function syncSubagentItems(envId: string, ids: string[]) {
  const keep = new Set(ids);
  for (const [id, entry] of subagentItems) {
    if (!keep.has(id)) {
      entry.stop();
      subagentItems.delete(id);
    }
  }
  batch(() => {
    for (const id of ids) {
      if (subagentItems.has(id)) continue;
      const value = signal<ItemView | undefined>(Client.item(envId, id) ?? undefined);
      const stop = Client.onItem(envId, id, (update) => {
        switch (update.kind) {
          case "append":
            value.update((current) => (current ? { ...current, text: current.text + update.text } : current));
            return;
          case "full":
            if (update.item) {
              const next = update.item;
              batch(() => {
                value.set(next);
                subagentRev.update((rev) => rev + 1);
              });
            }
        }
      });
      subagentItems.set(id, { value, stop });
    }
    subagentIdsSignal.set(ids);
    subagentRev.update((rev) => rev + 1);
  });
}

export function unwatchSubagent() {
  for (const stop of subagentStops) stop();
  subagentStops = [];
  for (const entry of subagentItems.values()) entry.stop();
  subagentItems.clear();
  subagentSelection.set(null);
  subagentIdsSignal.set([]);
  subagentTurnsSignal.set([]);
}

export function watchSubagent(threadId: string, envId: string = LOCAL) {
  const current = subagentSelection();
  if (current && current.envId === envId && current.threadId === threadId) return;
  unwatchSubagent();
  subagentSelection.set({ envId, threadId });
  syncSubagentItems(envId, Client.threadItems(envId, threadId));
  subagentTurnsSignal.set(Client.turns(envId, threadId));
  subagentStops = [
    Client.onThreadItems(envId, threadId, (ids) => syncSubagentItems(envId, ids)),
    Client.onTurns(envId, threadId, (next) => subagentTurnsSignal.set(next)),
  ];
}

export const subagentThreadId = () => subagentSelection()?.threadId ?? null;
export const subagentEnvId = () => subagentSelection()?.envId ?? null;
export function subagentThread(): ThreadView | undefined {
  const selected = subagentSelection();
  if (!selected) return undefined;
  return threadsSignal().find((thread) => thread.threadId === selected.threadId && thread.envId === selected.envId);
}
export const subagentItemIds = () => subagentIdsSignal();
export const subagentTurns = () => subagentTurnsSignal();
export const subagentItem = (id: string) => subagentItems.get(id)?.value();
export function subagentItemForRowLayout(id: string) {
  subagentRev();
  return untracked(() => subagentItems.get(id)?.value());
}

export function workspaceImageRead(envId: string, threadId: string, path: string) {
  return Client.workspaceImageRead(envId, threadId, path);
}

export function toolOutputImageRead(envId: string, threadId: string, itemId: string, index: number) {
  return Client.toolOutputImageRead(envId, threadId, itemId, index);
}

export async function workspaceFileRead(threadId: string, path: string, envId: string = LOCAL): Promise<FileTextView> {
  return Client.workspaceFileRead(envId, threadId, path);
}

const loadingOlderSubagent = signal(false);

export async function loadOlderFor(envId: string, threadId: string, busySignal: Signal<boolean>) {
  if (busySignal()) return;
  if (!Client.hasOlder(envId, threadId)) return;
  busySignal.set(true);
  try {
    await Client.loadOlder(envId, threadId);
  } finally {
    busySignal.set(false);
  }
}

export async function loadOlder() {
  const selected = selection();
  if (!selected) return;
  await loadOlderFor(selected.envId, selected.threadId, loadingOlder);
}

export async function loadOlderSubagent() {
  const selected = subagentSelection();
  if (!selected) return;
  await loadOlderFor(selected.envId, selected.threadId, loadingOlderSubagent);
}
