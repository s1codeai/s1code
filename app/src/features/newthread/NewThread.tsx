import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { pickerSelection } from "../../store/models";
import { rememberModel } from "../../store/settings";
import { agentsIn, environmentOf, environments, isLive, isOnline, NO_WORKSPACE, projectKey, scratchProjectIn, workspacesIn } from "../../store/session";
import {
  clearDraftAgent,
  clearDraftIssue,
  draftIssue,
  clearDraftWorkspaceSeed,
  draftAgentId,
  draftWorkspaceSeed,
  newDraftRevision,
  newThreadEnv,
  newThreadProject as chosenProject,
  newThreadSelection,
  newThreadPermission,
  newThreadUsesScratch as noWorkspace,
  preferredProject,
  setNewThreadTarget,
  type ProjectTarget,
} from "../../store/selection";
import { composerDrafts, ensureScratchProject, createThreadFromDraft, linkIssue, sendInitialMessage } from "../../store/threads";
import { draftAttachments, draftOf, setDraft } from "../../shared/drafts";
import type { AgentView, EnvironmentView, ModelSelectionView, PermissionMode, WorkspaceRequest, WorktreeOptionsView } from "../../store/types";
import type { IconName } from "../../ui/icons";
import { Icon } from "../../ui/Icon";
import { ListItem } from "../../ui/ListItem";
import { composerInset, readingGutter } from "../../ui/layout";
import { Menu, MenuItem, MenuNote, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { Button } from "../../ui/Button";
import { failureText } from "../../shared/failures";
import { Txt } from "../../ui/Txt";
import { issueError } from "../thread/Issues";
import { ComposerBar } from "../composer/ComposerBar";
import { connectionDetail } from "../../shared/connection";
import { supportedMode } from "../composer/permission";
import { ModelPicker } from "../composer/ModelPicker";
import { report, reportAsync } from "../../shared/feedback";
import { MainTitleBar } from "../shell/Chrome";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { addProjectIn } from "./actions";
import { openPairDialog } from "../environments/actions";
import { environmentName } from "../../shared/names";
import { initializeGit } from "../workbench/git";
import { CloneProgress, pendingClone } from "./CloneProgress";
import { createNewThreadGitOptions } from "./git";

const checkoutUrl = () => {
  const seed = draftWorkspaceSeed();
  return seed && seed.projectId === chosenProject()?.projectId ? seed.request.pullRequestCheckout?.pullRequest.url : undefined;
};
const draftKey = () => composerDrafts.newThreadKey(newThreadEnv(), checkoutUrl());
const draft = () => draftOf(draftKey());
const modeChoice = signal<{ target: string; mode: PermissionMode } | null>(null);
const modelChoice = signal<{ target: string; revision: number; selection: ModelSelectionView } | null>(null);
const planChoice = signal(false);
const pendingSend = signal<{ envId: string; threadId: string; text: string; checkout?: string; issueUrl?: string } | null>(null);
const pendingInitialMessage = () => {
  const pending = pendingSend();
  return pending?.envId === newThreadEnv() && pending.checkout === checkoutUrl() ? pending : null;
};
const workspaceChoice = signal<{ target: string; request: WorkspaceRequest } | null>(null);

const starters: { id: string; icon: IconName; label: () => string; prompt: () => string }[] = [
  { id: "explain", icon: "search", label: () => t("new.starter.explain"), prompt: () => t("new.starter.explainPrompt") },
  { id: "review", icon: "diff", label: () => t("new.starter.review"), prompt: () => t("new.starter.reviewPrompt") },
  { id: "tests", icon: "check-circle", label: () => t("new.starter.tests"), prompt: () => t("new.starter.testsPrompt") },
];

const chosenEnv = newThreadEnv;
const draftTarget = () => {
  const project = chosenProject();
  return project ? projectKey(project) : chosenEnv();
};

const envAgents = () => agentsIn(chosenEnv());
const envOnline = () => isOnline(chosenEnv());

function chosenMode(): PermissionMode {
  const picked = modeChoice();
  const effective = picked?.target === draftTarget() ? picked.mode : newThreadPermission(chosenEnv(), chosenProject()?.projectId);
  return supportedMode(chosenAgent()?.capabilities.permissionModes ?? [], effective);
}

function chosenModel(): ModelSelectionView | undefined {
  const picked = modelChoice();
  const choice = !draftAgentId() && picked?.target === draftTarget() && (picked.revision === newDraftRevision() || draft().trim())
    ? picked.selection : null;
  return choice && envAgents().some((agent) => agent.available && agent.agentId === choice.agentId)
    ? pickerSelection(chosenEnv(), choice.agentId, undefined, choice)
    : newThreadSelection(chosenProject()?.projectId, chosenEnv());
}

function chooseNoWorkspace(envId: string) {
  const previous: ProjectTarget = { envId: chosenEnv(), projectId: preferredProject() };
  setNewThreadTarget({ envId, projectId: NO_WORKSPACE });
  reportAsync(ensureScratchProject(envId).then((result) => {
    if (!result.ok && chosenEnv() === envId && preferredProject() === NO_WORKSPACE) setNewThreadTarget(previous);
    return result;
  }));
}

function EnvironmentProjects(props: { env: EnvironmentView }) {
  const envId = () => props.env.envId;
  const here = () => chosenEnv() === envId();
  const online = () => props.env.connection === "online";
  return (
    <>
      <MenuNote
        testID={`new-env-${envId()}`}
        leading={<EnvIndicator envId={envId()} />}
        text={environmentName(props.env)}
        detail={online() ? undefined : connectionDetail(props.env)}
      />
      <Each of={workspacesIn(envId())} key={projectKey}>
        {(project) => (
          <MenuItem
            checkable
            checked={here() && !noWorkspace() && chosenProject()?.projectId === project().projectId}
            label={project().name}
            onSelect={() => setNewThreadTarget({ envId: envId(), projectId: project().projectId })}
          />
        )}
      </Each>
      <MenuItem
        testID={`new-no-workspace-${envId()}`}
        checkable
        checked={here() && noWorkspace()}
        label={t("new.noWorkspace")}
        disabled={!isLive() || !online()}
        onSelect={() => chooseNoWorkspace(envId())}
      />
      <MenuItem
        testID={`new-add-project-${envId()}`}
        icon="workspace-add"
        disabled={!isLive() || !online()}
        label={t("new.addProject")}
        onSelect={() => addProjectIn(envId())}
      />
    </>
  );
}

function chosenAgent(): AgentView | undefined {
  const id = chosenModel()?.agentId;
  return envAgents().find((agent) => agent.agentId === id);
}

function WorkspaceMenu() {
  return (
    <Menu
      label={t("new.project")}
      align="start"
      placement="bottom"
      trigger={
        <MenuTrigger
          variant="inline"
          testID="new-project-menu"
          leading={
            <View class="shrink-0 pl-[5px]">
              <EnvIndicator envId={chosenEnv()} />
            </View>
          }
          label={noWorkspace() ? t("new.noWorkspace") : (chosenProject()?.name ?? t("new.project"))}
          detail={envOnline() ? undefined : connectionDetail(environmentOf(chosenEnv()))}
          detailTone="warning"
        />
      }
    >
      <Each of={environments()} key={(env) => env.envId}>
        {(env, index) => (
          <>
            <If when={index() > 0}><MenuSeparator /></If>
            <EnvironmentProjects env={env()} />
          </>
        )}
      </Each>
      <MenuSeparator />
      <MenuItem testID="new-add-environment" icon="plus" label={t("remote.add")} onSelect={openPairDialog} />
    </Menu>
  );
}

const modeLabels: Record<WorkspaceRequest["mode"], () => string> = {
  worktree: () => t("new.worktree.new"),
  existingWorktree: () => t("new.worktree.currentWorktree"),
  root: () => t("new.worktree.current"),
};

function WorktreePickers(props: {
  options: WorktreeOptionsView;
  workspace: WorkspaceRequest;
  onChange: (request: WorkspaceRequest) => void;
}) {
  const mode = () => props.workspace.mode;
  const previousLabel = () => props.options.previousBranch
    ? t("new.worktree.previousBranch", { branch: props.options.previousBranch })
    : t("new.worktree.previous");
  const label = () => modeLabels[mode()]();
  const refLabel = () => {
    const branch = props.workspace.baseRef;
    if (!branch) return t("new.worktree.selectRef");
    const fromRemote = props.workspace.startFromOrigin && !branch.remote;
    return fromRemote ? t("new.worktree.fromRemote", { branch: branch.name }) : t("new.worktree.from", { branch: branch.name });
  };
  return (
    <>
      <Menu label={t("envbar.runOn")} align="start" placement="bottom"
        trigger={<MenuTrigger variant="inline" testID="new-worktree-mode" icon="folder" label={label()} />}
      >
        <MenuItem testID="new-mode-root" checkable checked={mode() === "root"} label={t("new.worktree.current")}
          onSelect={() => props.onChange({ mode: "root" })} />
        <MenuItem testID="new-mode-worktree" checkable checked={mode() === "worktree"} label={t("new.worktree.new")}
          disabled={props.options.branches.length === 0}
          onSelect={() => props.onChange({
            mode: "worktree", baseRef: props.options.baseRef, startFromOrigin: props.options.startFromOrigin,
          })} />
        <If when={props.options.previousPath}>
          {(path) => <MenuItem testID="new-mode-existing" checkable checked={mode() === "existingWorktree"} label={previousLabel()}
            onSelect={() => props.onChange({
              mode: "existingWorktree", path: path(), branch: props.options.previousBranch, startFromOrigin: false,
            })} />}
        </If>
      </Menu>
      <If when={mode() === "root" ? props.options.currentBranch : undefined}>
        {(branch) => (
          <View testID="new-current-branch" class="min-w-0 shrink flex-row items-center gap-1" accessibilityLabel={t("new.worktree.currentBranch", { branch: branch() })}>
            <Icon name="branch" size={14} tone="3" />
            <Txt size="small" tone="3" lines={1} shrink>{branch()}</Txt>
          </View>
        )}
      </If>
      <If when={mode() === "worktree"}>
        <Menu label={t("new.worktree.selectRef")} align="start" placement="bottom"
          trigger={<MenuTrigger variant="inline" testID="new-worktree-base" icon="branch" label={refLabel()} />}
        >
          <If when={props.options.hasRemote}>
            <MenuItem checkable checked={props.workspace.startFromOrigin ?? false} label={t("new.worktree.startFromOrigin")}
              onSelect={() => props.onChange({ ...props.workspace, startFromOrigin: !props.workspace.startFromOrigin })} />
            <MenuSeparator />
          </If>
          <Each of={props.options.branches} key={(ref) => `${ref.remote}:${ref.name}`}>
            {(ref) => <MenuItem testID={`new-worktree-ref-${ref().remote ? "remote-" : ""}${ref().name}`} label={ref().name} checkable
              description={ref().remote ? t("new.worktree.remoteRef") : t("new.worktree.localRef")}
              checked={props.workspace.baseRef?.name === ref().name && props.workspace.baseRef?.remote === ref().remote}
              onSelect={() => props.onChange({ ...props.workspace, baseRef: ref() })} />}
          </Each>
        </Menu>
      </If>
    </>
  );
}

function Starters(props: { onPick: (prompt: string) => void }) {
  return (
    <View testID="new-starters" class="px-[7px] pt-2">
      <Each of={starters} key={(starter) => starter.id}>
        {(starter) => (
          <ListItem
            testID={"new-starter-" + starter().id}
            icon={starter().icon}
            label={starter().label()}
            onPress={() => props.onPick(starter().prompt())}
          />
        )}
      </Each>
    </View>
  );
}

function Compose() {
  const stage = signal<"creating" | "sending" | null>(null);
  const sending = () => stage() !== null;
  const error = signal<{ text: string; detail?: string | null; localFallback?: boolean } | null>(null);
  const insertion = signal<{ id: number; text: string } | undefined>(undefined);
  const { options, initTarget, expected: optionsExpected, loading: optionsLoading, refetch } = createNewThreadGitOptions();
  const workspace = (): WorkspaceRequest => {
    const seed = draftWorkspaceSeed();
    const preferred = workspaceChoice();
    if (seed && seed.projectId === chosenProject()?.projectId) return seed.request;
    if (preferred?.target === draftTarget()) return preferred.request;
    return options()?.preferWorktree
      ? { mode: "worktree", baseRef: options()?.baseRef, startFromOrigin: options()?.startFromOrigin }
      : { mode: "root" };
  };
  const chooseWorkspace = (request: WorkspaceRequest) => {
    const projectId = chosenProject()?.projectId;
    if (projectId) {
      clearDraftWorkspaceSeed();
      workspaceChoice.set({ target: draftTarget(), request });
    }
  };
  const baseChosen = () => workspace().mode !== "worktree" || workspace().baseRef != null;
  const attachments = () => chosenAgent()?.capabilities.attachments === true;
  const attachKey = draftKey;
  const hasImages = () => draftAttachments(attachKey()).length > 0;
  const draftReady = () => !optionsLoading() && !pendingClone(chosenProject()) && baseChosen() && (draft().trim().length > 0 || hasImages()) && (noWorkspace() || chosenProject() !== undefined) && chosenAgent() !== undefined;
  const ready = () => isLive() && envOnline() && !sending() && (pendingInitialMessage() !== null || draftReady());
  const stageText = (current: "creating" | "sending") => {
    if (current === "sending") return t("new.worktree.sendingFirst");
    return workspace().mode === "worktree" ? t("new.worktree.creating") : t("new.worktree.creatingThread");
  };
  const target = async (): Promise<string | undefined> => {
    if (!noWorkspace()) return chosenProject()?.projectId;
    const existing = scratchProjectIn(chosenEnv())?.projectId;
    if (existing) return existing;
    const ensured = await ensureScratchProject(chosenEnv());
    if (!ensured.ok) report(ensured);
    return ensured.ok ? (ensured.id ?? undefined) : undefined;
  };
  const submit = async () => {
    if (!ready()) return;
    error.set(null);
    try {
      let pending = pendingInitialMessage();
      if (!pending) {
        const choice = chosenModel();
        const agent = chosenAgent();
        if (!choice || !agent) return;
        const chosenWorkspace = workspace();
        const envId = chosenEnv();
        const permission = chosenMode();
        const text = draft();
        stage.set("creating");
        const projectId = await target();
        if (!projectId) return;
        const { modelId: model, effort, serviceTier } = choice;
        const plan = planChoice() && agent.capabilities.plan;
        const result = await createThreadFromDraft({
          envId,
          projectId, agentId: agent.agentId, mode: permission, model, effort, serviceTier, plan, workspace: chosenWorkspace,
        }, text);
        if (!result.ok || !result.id) {
          error.set({ text: failureText(result.code), detail: result.detail, localFallback: result.code === "worktreeFetchFailed" });
          return;
        }
        const issue = draftIssue();
        pending = { envId, threadId: result.id, text, checkout: chosenWorkspace.pullRequestCheckout?.pullRequest.url, issueUrl: issue?.projectId === projectId ? issue.url : undefined };
        pendingSend.set(pending);
      }
      stage.set("sending");
      if (pending.issueUrl) {
        const linked = await linkIssue({ envId: pending.envId, threadId: pending.threadId }, pending.issueUrl);
        if (linked.error) {
          error.set({ text: issueError(linked.error) });
          return;
        }
        pendingSend.set({ ...pending, issueUrl: undefined });
      }
      const result = await sendInitialMessage(pending.envId, pending.threadId, pending.text, pending.checkout);
      if (result.ok) {
        pendingSend.set(null);
        const key = composerDrafts.newThreadKey(pending.envId, pending.checkout);
        if (draftOf(key) === pending.text) setDraft(key, "");
        modelChoice.set(null);
        modeChoice.set(null);
        planChoice.set(false);
        workspaceChoice.set(null);
        clearDraftWorkspaceSeed();
        clearDraftIssue();
      } else {
        error.set({ text: t("new.worktree.firstMessageFailed"), detail: failureText(result.code) });
      }
    } catch {
      error.set({ text: failureText(undefined) });
    } finally {
      stage.set(null);
    }
  };
  const choose = (selection: ModelSelectionView) => {
    const previous = chosenModel();
    const optionsOnly = previous?.agentId === selection.agentId && previous.modelId === selection.modelId;
    modelChoice.set({ target: draftTarget(), revision: newDraftRevision(), selection });
    clearDraftAgent();
    reportAsync(rememberModel(selection, optionsOnly, chosenEnv()));
  };
  return (
    <View class="relative w-full gap-2">
      <View class="pb-4">
        <Txt testID="new-title" size="hero" weight="semibold">
          {t("new.title")}
        </Txt>
      </View>
      <If when={chosenProject()}>{(project) => <CloneProgress project={project()} />}</If>
      <If when={workspace().pullRequestCheckout}>
        {(checkout) => (
          <View class="min-w-0 flex-row items-center gap-2 px-4 pb-1" testID="pr-thread-draft">
            <Icon name="pull-request" size={14} tone="3" />
            <Txt size="small" tone="2" lines={1} shrink>
              {t("prThread.draft", {
                number: checkout().pullRequest.number, title: checkout().pullRequest.title, branch: checkout().branch,
              })}
            </Txt>
          </View>
        )}
      </If>
      <If when={draftIssue()?.projectId === chosenProject()?.projectId ? draftIssue() : null}>
        {(issue) => <View class="flex-row items-center gap-1 pb-1">
          <Button label={t("forge.linkedIssue", { number: issue().url.split("/").at(-1) ?? "" })}
            icon="info" variant="outline" accessibilityLabel={t("forge.removeIssue")}
            onPress={() => {
              clearDraftIssue();
              const pending = pendingInitialMessage();
              if (pending?.issueUrl) pendingSend.set({ ...pending, issueUrl: undefined });
            }} testID="forge-draft-issue" />
        </View>}
      </If>
      <ComposerBar
        envId={chosenEnv()}
        project={chosenProject()}
        files={!noWorkspace()}
        agentId={chosenAgent()?.agentId}
        planID="new-plan-mode"
        plan={chosenAgent()?.capabilities.plan ? { active: planChoice(), onChange: (plan) => planChoice.set(plan) } : undefined}
        inputID="new-input"
        barID="new-composer-bar"
        plusID="new-plus-menu"
        sendID="new-send"
        attachments={attachments()}
        attachKey={attachKey()}
        draft={draft()}
        placeholder={t("new.placeholder")}
        autoFocus
        roomy
        insertion={insertion()}
        disabled={!ready()}
        onChange={(value) => { if (!pendingInitialMessage()) setDraft(draftKey(), value); }}
        onSend={() => void submit()}
        picker={(panel, anchor) => (
          <ModelPicker
            panel={panel}
            composerAnchor={anchor()}
            catalog={envAgents()}
            envId={chosenEnv()}
            testID="new-agent-menu"
            agentTestID="new-agent"
            selection={chosenModel()}
            permission={chosenMode()}
            onChoose={choose}
            onPermission={(mode) => modeChoice.set({ target: draftTarget(), mode })}
          />
        )}
      />
      <View testID="new-status-line" class="h-6 flex-row items-center gap-3" style={{ paddingHorizontal: composerInset }}>
        <WorkspaceMenu />
        <If when={options()?.repository ? options() : undefined}>
          {(available) => <WorktreePickers options={available()} workspace={workspace()} onChange={chooseWorkspace} />}
        </If>
      </View>
      <View class="absolute left-0 right-0 top-full gap-2 pt-2">
        <If when={optionsExpected() && options() == null}>
          <View class="flex-row flex-wrap items-center gap-2 px-[15px]">
            <Txt size="small" tone={options() === null ? "warning" : "3"} shrink>
              {options() === null ? t("new.worktree.optionsFailed") : t("new.worktree.loading")}
            </Txt>
            <If when={options() === null}>
              <Button label={t("new.worktree.retry")} onPress={refetch} />
            </If>
            <If when={workspace().mode !== "root"}>
              <Button label={t("new.worktree.current")} onPress={() => chooseWorkspace({ mode: "root" })} />
            </If>
          </View>
        </If>
        <If when={initTarget()}>
          {(target) => (
            <View class="flex-row flex-wrap items-center gap-2 px-[15px]">
              <Txt size="small" tone="3">{t("new.git.notRepository")}</Txt>
              <Button testID="new-git-initialize" label={initializeGit.busy() ? t("git.action.initializing") : t("git.action.initialize")}
                disabled={initializeGit.busy()} onPress={() => void initializeGit(target())} />
            </View>
          )}
        </If>
        <If when={options()?.repository && options()?.branches.length === 0}>
          <View class="px-[15px]"><Txt size="small" tone="3">{t("new.worktree.noCommits")}</Txt></View>
        </If>
        <If when={stage()}>
          {(value) => <View class="px-[15px]"><Txt size="small" tone="3" testID="new-launch-stage">{stageText(value())}</Txt></View>}
        </If>
        <If when={error()}>
          {(problem) => <View class="gap-1 px-[15px]" testID="new-launch-error">
            <Txt size="small" tone="warning">{problem().text}</Txt>
            <If when={problem().detail}>{(detail) => <Txt size="code" tone="3">{detail()}</Txt>}</If>
            <View class="flex-row flex-wrap items-center gap-2">
              <Button label={t("new.worktree.retry")} disabled={!ready()} onPress={() => void submit()} />
              <If when={problem().localFallback}>
                <Button testID="new-worktree-use-local-base" label={t("new.worktree.useLocalBase")} onPress={() => {
                  chooseWorkspace({ ...workspace(), startFromOrigin: false });
                  void submit();
                }} />
              </If>
            </View>
          </View>}
        </If>
        <If when={draft().length === 0 && !noWorkspace()}>
          <Starters onPick={(text) => insertion.set({ id: (insertion()?.id ?? 0) + 1, text })} />
        </If>
      </View>
    </View>
  );
}

export function NewThread() {
  return (
    <>
      <MainTitleBar besideWorkbench />
      <View class={`flex-1 items-center justify-center pb-16 ${readingGutter}`}>
        <View class="w-full max-w-[640px]">
          <Compose />
        </View>
      </View>
    </>
  );
}
